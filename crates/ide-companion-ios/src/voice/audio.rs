//! The conversation's sound: the audio session for calls over Bluetooth, the microphone converted to the API's
//! 24 kHz mono PCM16, and the answer played through a player node.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2_avf_audio::{
    AVAudioApplication, AVAudioApplicationRecordPermission, AVAudioBuffer, AVAudioCommonFormat, AVAudioConverter,
    AVAudioConverterInputStatus, AVAudioEngine, AVAudioEngineConfigurationChangeNotification, AVAudioFormat,
    AVAudioPCMBuffer, AVAudioPacketCount, AVAudioPlayerNode, AVAudioSession, AVAudioSessionCategoryOptions,
    AVAudioSessionCategoryPlayAndRecord, AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType,
    AVAudioSessionInterruptionTypeKey, AVAudioSessionModeDefault, AVAudioSessionModeVoiceChat,
    AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
    AVAudioSessionSetActiveOptions, AVAudioTime,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSOperationQueue, NSString};

use crate::speech::realtime::{RATE, begins};

/// What changed under the sound of a conversation or a dictation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// A call or another app took the sound.
    Interrupted,
    /// The sound came back.
    Resumed,
    /// The engine stopped, for a new route such as a headset leaving.
    Rerouted,
}

/// Microphone samples, called on the audio thread.
pub(crate) type Mic = Arc<dyn Fn(Vec<i16>) + Send + Sync>;
/// Told when the last scheduled answer finished playing, called on an audio thread.
pub(crate) type Drained = Arc<dyn Fn() + Send + Sync>;

/// How loud an answer plays on while a sound over it is judged.
const DUCKED: f32 = 0.35;

/// Sets up the session for a call: microphone and speaker, Bluetooth hands-free, the speaker rather than the earpiece.
pub(crate) fn activate() -> Result<(), String> {
    activate_in(true)
}

/// Sets up the session for dictation, without the call mode's echo cancelling that only an answer needs.
pub(crate) fn activate_for_dictation() -> Result<(), String> {
    activate_in(false)
}

fn activate_in(call: bool) -> Result<(), String> {
    // SAFETY: the shared session and its constants are valid for the process's life.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let category = AVAudioSessionCategoryPlayAndRecord.ok_or("no category")?;
        let mode = if call {
            AVAudioSessionModeVoiceChat
        } else {
            AVAudioSessionModeDefault
        }
        .ok_or("no mode")?;
        let options =
            AVAudioSessionCategoryOptions::AllowBluetoothHFP | AVAudioSessionCategoryOptions::DefaultToSpeaker;
        session
            .setCategory_mode_options_error(category, mode, options)
            .map_err(|e| e.localizedDescription().to_string())?;
        session
            .setActive_error(true)
            .map_err(|e| e.localizedDescription().to_string())
    }
}

/// Asks for the microphone once; `done` hears whether it may be used, on some thread.
pub(crate) fn permitted(done: impl FnOnce(bool) + Send + 'static) {
    // SAFETY: the shared application object is valid for the process's life.
    let permission = unsafe { AVAudioApplication::sharedInstance().recordPermission() };
    if permission != AVAudioApplicationRecordPermission::Undetermined {
        done(permission == AVAudioApplicationRecordPermission::Granted);
        return;
    }
    let done = std::sync::Mutex::new(Some(done));
    let block = RcBlock::new(move |granted: Bool| {
        if let Some(done) = done.lock().ok().and_then(|mut d| d.take()) {
            done(granted.as_bool());
        }
    });
    // SAFETY: the block only touches `Send` state, as the system's thread requires.
    unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&block) };
}

/// Gives the sound back to whatever played before.
pub(crate) fn deactivate() {
    // SAFETY: the shared session is valid for the process's life.
    let done = unsafe {
        AVAudioSession::sharedInstance()
            .setActive_withOptions_error(false, AVAudioSessionSetActiveOptions::NotifyOthersOnDeactivation)
    };
    if let Err(e) = done {
        crate::diag::failed("giving the sound back", &e.localizedDescription());
    }
}

/// The engine with the microphone's tap and the answer's player.
pub(crate) struct Audio {
    engine: Retained<AVAudioEngine>,
    player: Retained<AVAudioPlayerNode>,
    format: Retained<AVAudioFormat>,
    mic: Mic,
    drained: Drained,
    /// Whether the sound is a call's, with the speaker's echo cancelled.
    echo: bool,
    pending: Arc<AtomicUsize>,
    /// Frames scheduled since the player last started.
    scheduled: Cell<u64>,
    /// The frames played when the answer was paused, while it is.
    held: Cell<Option<u64>>,
    observers: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl Audio {
    /// Starts the engine; `mic` gets the microphone's samples, `drained` hears when an answer finished playing, `echo`
    /// cancels the speaker's sound in the microphone.
    pub(crate) fn start(mic: Mic, drained: Drained, echo: bool) -> Result<Audio, String> {
        // SAFETY: the format is a plain PCM description, the engine and player are fresh.
        let (engine, player, format) = unsafe {
            let format = AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
                AVAudioFormat::alloc(),
                AVAudioCommonFormat::PCMFormatFloat32,
                RATE,
                1,
                false,
            )
            .ok_or("no output format")?;
            (AVAudioEngine::new(), AVAudioPlayerNode::new(), format)
        };
        // SAFETY: the engine is stopped; voice processing cancels the speaker's echo so the user can interrupt.
        if echo && let Err(e) = unsafe { engine.inputNode().setVoiceProcessingEnabled_error(true) } {
            crate::diag::failed("cancelling the speaker's echo", &e.localizedDescription());
        }
        // SAFETY: the player is attached before it is connected, both to this engine.
        unsafe {
            engine.attachNode(&player);
            engine.connect_to_format(&player, &engine.mainMixerNode(), Some(&format));
        }
        let audio = Audio {
            engine,
            player,
            format,
            mic,
            drained,
            echo,
            pending: Arc::new(AtomicUsize::new(0)),
            scheduled: Cell::new(0),
            held: Cell::new(None),
            observers: RefCell::new(Vec::new()),
        };
        audio.run()?;
        Ok(audio)
    }

    /// Installs the tap for the input's current format and starts the engine and the player.
    fn run(&self) -> Result<(), String> {
        // SAFETY: the engine is stopped, so the tap and the formats may change.
        unsafe {
            let input = self.engine.inputNode();
            input.removeTapOnBus(0);
            let from = input.outputFormatForBus(0);
            if from.sampleRate() <= 0.0 || from.channelCount() == 0 {
                return Err("no microphone".into());
            }
            let to = AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
                AVAudioFormat::alloc(),
                AVAudioCommonFormat::PCMFormatInt16,
                RATE,
                1,
                false,
            )
            .ok_or("no input format")?;
            let converter = AVAudioConverter::initFromFormat_toFormat(AVAudioConverter::alloc(), &from, &to)
                .ok_or("no converter")?;
            let mic = Arc::clone(&self.mic);
            let tap = RcBlock::new(move |buffer: NonNull<AVAudioPCMBuffer>, _when: NonNull<AVAudioTime>| {
                if let Some(samples) = convert(&converter, &to, buffer.as_ref()) {
                    mic(samples);
                }
            });
            input.installTapOnBus_bufferSize_format_block(0, 2400, Some(&from), RcBlock::as_ptr(&tap));
            self.engine.prepare();
            self.engine
                .startAndReturnError()
                .map_err(|e| e.localizedDescription().to_string())?;
            self.player.play();
        }
        self.scheduled.set(0);
        self.held.set(None);
        self.set_volume(1.0);
        Ok(())
    }

    /// Starts again after an interruption or a new route.
    pub(crate) fn restart(&self) -> Result<(), String> {
        self.stop_engine();
        activate_in(self.echo)?;
        self.run()
    }

    fn stop_engine(&self) {
        // SAFETY: stopping a player and an engine is always allowed.
        unsafe {
            self.player.stop();
            self.engine.inputNode().removeTapOnBus(0);
            self.engine.stop();
        }
    }

    /// Stops everything and stops watching the session.
    pub(crate) fn stop(&self) {
        self.stop_engine();
        let center = NSNotificationCenter::defaultCenter();
        for observer in self.observers.borrow_mut().drain(..) {
            let observer: &AnyObject = observer.as_ref();
            // SAFETY: the observer was returned by this center.
            unsafe { center.removeObserver(observer) };
        }
    }

    /// Plays `samples` after what is already scheduled; gives the frame they start at.
    pub(crate) fn play(&self, samples: &[i16]) -> u64 {
        let start = begins(self.scheduled.get(), self.played(), self.playing());
        let Ok(frames) = u32::try_from(samples.len()) else {
            return start;
        };
        // SAFETY: the buffer has room for `frames` float samples in its one channel, written before it is scheduled.
        unsafe {
            let Some(buffer) =
                AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &self.format, frames)
            else {
                return start;
            };
            buffer.setFrameLength(frames);
            let channel = (*buffer.floatChannelData()).as_ptr();
            for (at, sample) in samples.iter().enumerate() {
                *channel.add(at) = f32::from(*sample) / 32768.0;
            }
            self.pending.fetch_add(1, Ordering::SeqCst);
            let pending = Arc::clone(&self.pending);
            let drained = Arc::clone(&self.drained);
            let done = RcBlock::new(move || {
                if pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                    drained();
                }
            });
            self.player
                .scheduleBuffer_completionHandler(&buffer, RcBlock::as_ptr(&done));
            if self.held.get().is_none() && !self.player.isPlaying() {
                self.player.play();
            }
        }
        self.scheduled.set(start + u64::from(frames));
        start
    }

    /// Whether the engine runs; it stops on its own for an interruption or a new route.
    pub(crate) fn running(&self) -> bool {
        // SAFETY: reading the engine's state has no requirements.
        unsafe { self.engine.isRunning() }
    }

    pub(crate) fn playing(&self) -> bool {
        self.pending.load(Ordering::SeqCst) > 0
    }

    /// The frames played since the player last started.
    pub(crate) fn played(&self) -> u64 {
        if let Some(held) = self.held.get() {
            return held;
        }
        // SAFETY: reading the player's clock has no requirements.
        unsafe {
            self.player
                .lastRenderTime()
                .and_then(|now| self.player.playerTimeForNodeTime(&now))
                .filter(|t| t.isSampleTimeValid())
                .map_or(0, |t| u64::try_from(t.sampleTime()).unwrap_or(0))
        }
    }

    /// Drops what is scheduled, for the user interrupting the answer.
    pub(crate) fn flush(&self) {
        // SAFETY: stopping and restarting a player of a running engine is allowed.
        unsafe {
            self.player.stop();
            self.player.play();
        }
        self.scheduled.set(0);
        self.held.set(None);
        self.set_volume(1.0);
    }

    /// Plays the answer more quietly while a sound is judged.
    pub(crate) fn duck(&self) {
        self.set_volume(DUCKED);
    }

    /// Pauses the answer where it is.
    pub(crate) fn hold(&self) {
        if self.held.get().is_none() {
            self.held.set(Some(self.played()));
            // SAFETY: pausing a player of a running engine is allowed.
            unsafe { self.player.pause() };
        }
    }

    /// Plays the answer on as before [`Audio::duck`] and [`Audio::hold`].
    pub(crate) fn release(&self) {
        self.set_volume(1.0);
        if self.held.take().is_some() && self.running() {
            // SAFETY: the player is attached to the running engine.
            unsafe { self.player.play() };
        }
    }

    fn set_volume(&self, volume: f32) {
        // SAFETY: the mixer takes any volume from 0 to 1.
        unsafe { self.engine.mainMixerNode().setOutputVolume(volume) };
    }

    /// Calls `f` on the main thread for interruptions and route changes.
    pub(crate) fn observe(&self, f: impl Fn(Change) + 'static) {
        let f = std::rc::Rc::new(f);
        let center = NSNotificationCenter::defaultCenter();
        let queue = NSOperationQueue::mainQueue();
        // SAFETY: the notification names are constants of AVFAudio.
        let names = unsafe {
            [
                AVAudioSessionInterruptionNotification,
                AVAudioSessionRouteChangeNotification,
                Some(AVAudioEngineConfigurationChangeNotification),
            ]
        };
        for name in names.into_iter().flatten() {
            let f = std::rc::Rc::clone(&f);
            let block = RcBlock::new(move |note: NonNull<NSNotification>| {
                // SAFETY: the center passes a valid notification for the call.
                if let Some(change) = change_of(unsafe { note.as_ref() }) {
                    f(change);
                }
            });
            // SAFETY: the block runs on the main queue, where the conversation and the dictation live.
            let observer =
                unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&queue), &block) };
            self.observers.borrow_mut().push(observer);
        }
    }
}

/// Converts one tap buffer to the API's format.
fn convert(converter: &AVAudioConverter, to: &AVAudioFormat, buffer: &AVAudioPCMBuffer) -> Option<Vec<i16>> {
    // SAFETY: the buffers are valid for the call; the input block hands the tap's buffer over once.
    unsafe {
        // Four times the input covers microphones down to the 8 kHz of narrowband Bluetooth hands-free.
        let capacity = buffer.frameLength().saturating_mul(4).saturating_add(64);
        let out = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), to, capacity)?;
        let given = Cell::new(false);
        let input: *const AVAudioPCMBuffer = buffer;
        let feed = RcBlock::new(
            move |_count: AVAudioPacketCount, status: NonNull<AVAudioConverterInputStatus>| {
                if given.replace(true) {
                    status.write(AVAudioConverterInputStatus::NoDataNow);
                    return std::ptr::null_mut();
                }
                status.write(AVAudioConverterInputStatus::HaveData);
                input.cast_mut().cast::<AVAudioBuffer>()
            },
        );
        let mut error = None;
        converter.convertToBuffer_error_withInputFromBlock(&out, Some(&mut error), RcBlock::as_ptr(&feed));
        if error.is_some() {
            return None;
        }
        let frames = out.frameLength() as usize;
        let channel = (*out.int16ChannelData()).as_ptr();
        Some(std::slice::from_raw_parts(channel, frames).to_vec())
    }
}

fn number(note: &NSNotification, key: Option<&'static NSString>) -> Option<usize> {
    let info = note.userInfo()?;
    let key: &AnyObject = key?.as_ref();
    let value = info.objectForKey(key)?;
    Some(value.downcast_ref::<NSNumber>()?.unsignedIntegerValue())
}

fn change_of(note: &NSNotification) -> Option<Change> {
    let name = note.name();
    // SAFETY: the keys and names are constants of AVFAudio.
    unsafe {
        if Some(&*name) == AVAudioSessionInterruptionNotification {
            let began = number(note, AVAudioSessionInterruptionTypeKey)? == AVAudioSessionInterruptionType::Began.0;
            return Some(if began { Change::Interrupted } else { Change::Resumed });
        }
        if Some(&*name) == AVAudioSessionRouteChangeNotification {
            let reason = number(note, AVAudioSessionRouteChangeReasonKey)?;
            let lost = reason == AVAudioSessionRouteChangeReason::OldDeviceUnavailable.0
                || reason == AVAudioSessionRouteChangeReason::NewDeviceAvailable.0;
            return lost.then_some(Change::Rerouted);
        }
    }
    Some(Change::Rerouted)
}
