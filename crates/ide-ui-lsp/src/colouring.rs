//! Colours for the files of languages that come from installed packages (E554): which package colours a file, and the
//! highlighter all editors share.

use std::ops::Range;
use std::sync::Arc;

use ide_document::{Change, Revision, Text};
use ide_extension_host::{Colours, DocumentNumber, Error, Grammar, Highlighter, Update};
use ide_extensions::{Language, Package};

use crate::editor::{Editor, state_of};
use crate::engine;
use crate::events::follower;
use crate::held::packaged::{ColourKey, Engine};
use crate::held::servers::Follower;
use crate::languages::first_line;
use crate::packages::packaged_grammar;

/// A language of a package that colours a file.
pub struct PackageColours {
    key: ColourKey,
    package: Package,
    language: Language,
    engine: Arc<Engine>,
    follower: Follower,
}

pub struct ReadyGrammar {
    highlighter: Arc<Highlighter>,
    grammar: Arc<Grammar>,
}

/// A document a package's grammar colours, until this is dropped.
pub struct Colouring {
    highlighter: Arc<Highlighter>,
    document: DocumentNumber,
}

/// What colours the file of `view`, if its language comes from a package; `has_grammar` says whether the app has a
/// grammar of its own for it, which goes first unless the user chose otherwise.
pub fn package_colours(view: &dyn Editor, has_grammar: bool) -> Option<PackageColours> {
    let document = view.document();
    if document.is_large() {
        return None;
    }
    let state = state_of(view);
    let first_line = first_line(view);
    let (package, language) = packaged_grammar(&state, document.path()?, first_line.as_deref())?;
    if has_grammar && !state.packaged.catalog.borrow().goes_first(&language.name) {
        return None;
    }
    Some(PackageColours {
        key: ColourKey {
            package: package.root().to_path_buf(),
            language: language.name.clone(),
        },
        package,
        language,
        engine: state.packaged.engine.clone(),
        follower: follower(&state),
    })
}

impl PackageColours {
    pub fn key(&self) -> &ColourKey {
        &self.key
    }

    /// Reads the grammar, which may start the extensions; none if that fails, which is noted. Blocks, so only off the
    /// main thread.
    pub fn load(self) -> Option<ReadyGrammar> {
        self.ready()
            .inspect_err(|error| told("loading a grammar of an extension", error))
            .ok()
    }

    fn ready(&self) -> Result<ReadyGrammar, Error> {
        let extensions = engine::open(&self.engine, &self.follower)?;
        let mut all = self.engine.highlighting();
        let highlighter = match &all.highlighter {
            Some(highlighter) => highlighter.clone(),
            None => {
                let highlighter = Arc::new(Highlighter::new(&extensions)?);
                all.highlighter = Some(highlighter.clone());
                highlighter
            }
        };
        all.grammars.retain(|(_, grammar)| grammar.strong_count() > 0);
        let known = all.grammars.iter().find(|(key, _)| *key == self.key);
        let grammar = if let Some(grammar) = known.and_then(|(_, grammar)| grammar.upgrade()) {
            grammar
        } else {
            let grammar = highlighter.grammar(&self.package, &self.language)?;
            all.grammars.push((self.key.clone(), Arc::downgrade(&grammar)));
            grammar
        };
        Ok(ReadyGrammar { highlighter, grammar })
    }
}

impl ReadyGrammar {
    /// Colours `text`, first its bytes `visible`; `heard` gets the colours as they come, on a thread of their own.
    pub fn open(
        self,
        text: &Text,
        revision: Revision,
        visible: Range<usize>,
        heard: impl Fn(Colours) + Send + Sync + 'static,
    ) -> Colouring {
        let heard = move |update| match update {
            Update::Colours(colours) => heard(colours),
            Update::Unavailable(_, error) => told("colouring a document by an extension's grammar", &error),
        };
        let document = self.highlighter.open(&self.grammar, text, revision, visible, heard);
        Colouring {
            highlighter: self.highlighter,
            document,
        }
    }
}

impl Colouring {
    /// The document went through `changes` and is `text` now, of which the bytes `visible` are on screen.
    pub fn edited(&self, changes: &[Change], text: &Text, visible: Range<usize>) {
        self.highlighter.edited(self.document, changes, text);
        self.highlighter.visible(self.document, visible);
    }

    /// The bytes `visible` are on screen now.
    pub fn visible(&self, visible: Range<usize>) {
        self.highlighter.visible(self.document, visible);
    }
}

impl Drop for Colouring {
    fn drop(&mut self) {
        self.highlighter.close(self.document);
    }
}

fn told(what: &str, error: &Error) {
    if !matches!(error, Error::Stopped) {
        ide_core::diag::report(what, engine::words(error));
    }
}
