//! Wasmtime's engines, one for the code of extensions, which can be interrupted, and one for grammars, which cannot:
//! tree-sitter runs their lexers itself and sets no deadline (E548).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use wasmtime::{Cache, CacheConfig, Config, Engine};

use crate::line::lock;

/// How often a running extension is looked at for its time.
const TICK: Duration = Duration::from_millis(50);

pub(crate) struct Engines {
    pub(crate) extensions: Engine,
    pub(crate) grammars: Engine,
    ticker: Arc<Ticker>,
}

impl Engines {
    /// Engines that keep what they compile in the folder `cache`, so that each extension is compiled once; without one
    /// they compile anew at each start.
    pub(crate) fn new(cache: Option<&Path>) -> wasmtime::Result<Engines> {
        let mut config = Config::new();
        if let Some(folder) = cache {
            let mut places = CacheConfig::new();
            places.with_directory(folder);
            match Cache::new(places) {
                Ok(cache) => {
                    config.cache(Some(cache));
                }
                Err(error) => eprintln!("compiled code is not kept: {error}"),
            }
        }
        let grammars = Engine::new(&config)?;
        config.epoch_interruption(true);
        let extensions = Engine::new(&config)?;
        let ticker = Arc::new(Ticker::default());
        let (engine, theirs) = (extensions.clone(), ticker.clone());
        std::thread::Builder::new()
            .name("extension clock".into())
            .spawn(move || theirs.run(&engine))?;
        Ok(Engines {
            extensions,
            grammars,
            ticker,
        })
    }

    /// Counts the time for as long as the value lives.
    pub(crate) fn running(&self) -> Running {
        *lock(&self.ticker.running) += 1;
        self.ticker.changed.notify_all();
        Running(self.ticker.clone())
    }
}

/// The compiled code's folder in the service's own container; made if it is not there.
pub fn cache_folder() -> std::io::Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| std::io::Error::other("no home folder"))?;
    let folder = PathBuf::from(home).join("Library/Caches/compiled");
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Moves the engine's clock on while an extension runs, and sleeps while none does.
#[derive(Default)]
struct Ticker {
    running: Mutex<usize>,
    changed: Condvar,
}

impl Ticker {
    fn run(&self, engine: &Engine) {
        loop {
            {
                let mut running = lock(&self.running);
                while *running == 0 {
                    running = self
                        .changed
                        .wait(running)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            }
            std::thread::sleep(TICK);
            engine.increment_epoch();
        }
    }
}

pub(crate) struct Running(Arc<Ticker>);

impl Drop for Running {
    fn drop(&mut self) {
        *lock(&self.0.running) -= 1;
    }
}
