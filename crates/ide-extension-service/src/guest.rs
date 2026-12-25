//! One extension's exports, whichever version of the interface it was built for (E549).

use ide_extension_wire::{
    ApiVersion, Archive, Command, Completion, CompletionLabel, Done, HostCall, LabelPart, Operation, SettingsPlace,
    Status,
};
use wasmtime::Store;
use wasmtime::component::{Component, HasSelf, Linker, Resource};

use crate::bindings;
use crate::bindings::v0_6::lsp;
use crate::host::{Answer, State};
use crate::resources::{Folder, Unused};

/// An extension that runs.
pub(crate) trait Guest: Send {
    fn start(&self, store: &mut Store<State>) -> wasmtime::Result<()>;

    fn run(&self, store: &mut Store<State>, operation: &Operation, folder: Resource<Folder>) -> Answer<Done>;
}

/// Links and starts `component` with the interface `version`.
pub(crate) fn guest(
    version: ApiVersion,
    linker: &mut Linker<State>,
    store: &mut Store<State>,
    component: &Component,
) -> wasmtime::Result<Box<dyn Guest>> {
    match (version.0, version.1) {
        (0, 1) => v0_1(linker, store, component),
        (0, 2) => v0_2(linker, store, component),
        (0, 3) => v0_3(linker, store, component),
        (0, 4) => v0_4(linker, store, component),
        (0, 5) => v0_5(linker, store, component),
        _ => v0_6(linker, store, component),
    }
}

/// What the versions have in common: their worlds differ in types that only look alike.
macro_rules! interface {
    ($version:ident, project: $project:tt, additional: $additional:tt, completion: $completion:path) => {
        impl bindings::$version::ExtensionImports for State {
            fn get_settings(
                &mut self,
                place: Option<bindings::$version::SettingsLocation>,
                category: String,
                key: Option<String>,
            ) -> Answer<String> {
                self.text(HostCall::Settings {
                    category,
                    key,
                    place: place.map(|place| SettingsPlace {
                        worktree: place.worktree_id,
                        path: place.path,
                    }),
                })
            }

            fn download_file(
                &mut self,
                url: String,
                path: String,
                kind: bindings::$version::DownloadedFileType,
            ) -> Answer<()> {
                use bindings::$version::DownloadedFileType;
                let archive = match kind {
                    DownloadedFileType::Gzip => Archive::Gzip,
                    DownloadedFileType::GzipTar => Archive::TarGzip,
                    DownloadedFileType::Zip => Archive::Zip,
                    DownloadedFileType::Uncompressed => Archive::Plain,
                };
                self.download(url, path, archive)
            }

            fn make_file_executable(&mut self, path: String) -> Answer<()> {
                self.nothing(HostCall::MakeExecutable { path })
            }

            fn set_language_server_installation_status(
                &mut self,
                server: String,
                status: bindings::$version::LanguageServerInstallationStatus,
            ) -> wasmtime::Result<()> {
                use bindings::$version::LanguageServerInstallationStatus;
                let status = match status {
                    LanguageServerInstallationStatus::None => Status::None,
                    LanguageServerInstallationStatus::Downloading => Status::Downloading,
                    LanguageServerInstallationStatus::CheckingForUpdate => Status::Checking,
                    LanguageServerInstallationStatus::Failed(why) => Status::Failed(why),
                };
                self.status(server, status)
            }
        }

        impl bindings::$version::HostWorktree for State {
            fn id(&mut self, folder: Resource<Folder>) -> wasmtime::Result<u64> {
                Ok(self.table.get(&folder)?.id)
            }

            fn root_path(&mut self, folder: Resource<Folder>) -> wasmtime::Result<String> {
                Ok(self.table.get(&folder)?.root.clone())
            }

            fn read_text_file(&mut self, _: Resource<Folder>, path: String) -> Answer<String> {
                self.read_project(path)
            }

            fn which(&mut self, _: Resource<Folder>, name: String) -> wasmtime::Result<Option<String>> {
                State::which(self, name)
            }

            fn shell_env(&mut self, _: Resource<Folder>) -> wasmtime::Result<Vec<(String, String)>> {
                self.environment()
            }

            fn drop(&mut self, folder: Resource<Folder>) -> wasmtime::Result<()> {
                self.table.delete(folder)?;
                Ok(())
            }
        }

        impl bindings::$version::HostKeyValueStore for State {
            fn insert(&mut self, _: Resource<Unused>, _: String, _: String) -> Answer<()> {
                Ok(Err("not supported".into()))
            }

            fn drop(&mut self, _: Resource<Unused>) -> wasmtime::Result<()> {
                Ok(())
            }
        }

        interface!(@project $project $version);

        impl Guest for bindings::$version::Extension {
            fn start(&self, store: &mut Store<State>) -> wasmtime::Result<()> {
                self.call_init_extension(store)
            }

            fn run(&self, store: &mut Store<State>, operation: &Operation, folder: Resource<Folder>) -> Answer<Done> {
                Ok(match operation {
                    Operation::Command { server } => {
                        self.call_language_server_command(store, server, folder)?.map(|command| {
                            Done::Command(Command {
                                program: command.command,
                                args: command.args,
                                env: command.env,
                            })
                        })
                    }
                    Operation::InitializationOptions { server } => self
                        .call_language_server_initialization_options(store, server, folder)?
                        .map(Done::Json),
                    Operation::WorkspaceConfiguration { server } => self
                        .call_language_server_workspace_configuration(store, server, folder)?
                        .map(Done::Json),
                    Operation::AdditionalInitializationOptions { server, target } => interface!(
                        @additional $additional self.call_language_server_additional_initialization_options,
                        store, server, target, folder
                    ),
                    Operation::AdditionalWorkspaceConfiguration { server, target } => interface!(
                        @additional $additional self.call_language_server_additional_workspace_configuration,
                        store, server, target, folder
                    ),
                    Operation::Labels { server, completions } => {
                        let completions: Vec<_> = completions.iter().map($completion).collect();
                        self.call_labels_for_completions(store, server, &completions)?.map(|labels| {
                            use bindings::$version::CodeLabelSpan;
                            let part = |span| match span {
                                CodeLabelSpan::CodeRange(range) => LabelPart::Code(range.start, range.end),
                                CodeLabelSpan::Literal(own) => LabelPart::Text(own.text, own.highlight_name),
                            };
                            let label = |label: bindings::$version::CodeLabel| CompletionLabel {
                                code: label.code,
                                parts: label.spans.into_iter().map(part).collect(),
                                filter: (label.filter_range.start, label.filter_range.end),
                            };
                            Done::Labels(labels.into_iter().map(|one| one.map(label)).collect())
                        })
                    }
                })
            }
        }

        fn $version(
            linker: &mut Linker<State>,
            store: &mut Store<State>,
            component: &Component,
        ) -> wasmtime::Result<Box<dyn Guest>> {
            bindings::$version::Extension::add_to_linker::<_, HasSelf<_>>(linker, |state| state)?;
            Ok(Box::new(bindings::$version::Extension::instantiate(store, component, linker)?))
        }
    };
    (@project yes $version:ident) => {
        impl bindings::$version::HostProject for State {
            fn worktree_ids(&mut self, _: Resource<Unused>) -> wasmtime::Result<Vec<u64>> {
                Ok(Vec::new())
            }

            fn drop(&mut self, _: Resource<Unused>) -> wasmtime::Result<()> {
                Ok(())
            }
        }
    };
    (@project no $version:ident) => {};
    (@additional yes $self:ident.$call:ident, $store:expr, $server:expr, $target:expr, $folder:expr) => {
        $self.$call($store, $server, $target, $folder)?.map(Done::Json)
    };
    (@additional no $self:ident.$call:ident, $store:expr, $server:expr, $target:expr, $folder:expr) => {{
        let (_, _, _, _) = ($store, $server, $target, $folder);
        Ok(Done::Json(None))
    }};
}

interface!(v0_1, project: no, additional: no, completion: completion_0_1);
interface!(v0_2, project: yes, additional: no, completion: completion);
interface!(v0_3, project: yes, additional: no, completion: completion);
interface!(v0_4, project: yes, additional: yes, completion: completion);
interface!(v0_5, project: yes, additional: yes, completion: completion);
interface!(v0_6, project: yes, additional: yes, completion: completion);

impl bindings::v0_6::common::Host for State {}
impl bindings::v0_6::context_server::Host for State {}
impl bindings::v0_6::lsp::Host for State {}
impl bindings::v0_6::slash_command::Host for State {}
impl bindings::lsp_0_1::Host for State {}

impl bindings::v0_6::dap::Host for State {
    fn resolve_tcp_template(
        &mut self,
        _: bindings::v0_6::dap::TcpArgumentsTemplate,
    ) -> Answer<bindings::v0_6::dap::TcpArguments> {
        Ok(Err("debuggers of extensions are not supported".into()))
    }
}

/// Makes the function that turns a completion into the one of the types in `$lsp`.
macro_rules! completions {
    ($name:ident, $lsp:path $(, $details:ident)?) => {
        fn $name(from: &Completion) -> $lsp {
            use $lsp as Target;
            Target {
                label: from.label.clone(),
                $($details: from.label_details.as_ref().map(|(detail, description)| lsp::CompletionLabelDetails {
                    detail: detail.clone(),
                    description: description.clone(),
                }),)?
                detail: from.detail.clone(),
                kind: from.kind.map(Into::into),
                insert_text_format: from.insert_text_format.map(Into::into),
            }
        }
    };
}

completions!(completion, lsp::Completion, label_details);
completions!(completion_0_1, bindings::lsp_0_1::Completion);

/// The kinds and formats by the numbers the language server protocol gives them.
macro_rules! numbers {
    ($($lsp:tt)*) => {
        impl From<i32> for $($lsp)*::CompletionKind {
            fn from(number: i32) -> Self {
                match number {
                    1 => Self::Text,
                    2 => Self::Method,
                    3 => Self::Function,
                    4 => Self::Constructor,
                    5 => Self::Field,
                    6 => Self::Variable,
                    7 => Self::Class,
                    8 => Self::Interface,
                    9 => Self::Module,
                    10 => Self::Property,
                    11 => Self::Unit,
                    12 => Self::Value,
                    13 => Self::Enum,
                    14 => Self::Keyword,
                    15 => Self::Snippet,
                    16 => Self::Color,
                    17 => Self::File,
                    18 => Self::Reference,
                    19 => Self::Folder,
                    20 => Self::EnumMember,
                    21 => Self::Constant,
                    22 => Self::Struct,
                    23 => Self::Event,
                    24 => Self::Operator,
                    25 => Self::TypeParameter,
                    other => Self::Other(other),
                }
            }
        }

        impl From<i32> for $($lsp)*::InsertTextFormat {
            fn from(number: i32) -> Self {
                match number {
                    1 => Self::PlainText,
                    2 => Self::Snippet,
                    other => Self::Other(other),
                }
            }
        }
    };
}

numbers!(bindings::v0_6::lsp);
numbers!(bindings::lsp_0_1);
