//! What an extension can call, answered by asking the app. Nothing is decided here: the app knows the user's rights.

use ide_extension_wire::{Archive, HostAnswer, HostCall, HttpMethod, Redirects, Status};
use wasmtime::StoreLimits;
use wasmtime::component::{Resource, ResourceTable};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::bindings::v0_6::{github, http_client, nodejs, platform, process};
use crate::line::Asker;
use crate::resources::Chunks;

/// How much of a response one piece holds.
const CHUNK: usize = 64 * 1024;

/// What the store of one extension carries.
pub(crate) struct State {
    pub(crate) wasi: WasiCtx,
    pub(crate) table: ResourceTable,
    pub(crate) limits: StoreLimits,
    pub(crate) app: Asker,
    /// The path of the work folder as the guest sees it.
    pub(crate) work: String,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// The outer error ends the guest, the inner one is the guest's to read.
pub(crate) type Answer<T> = wasmtime::Result<Result<T, String>>;

/// What the app says to a question another answer belongs to.
fn odd(answer: HostAnswer) -> String {
    match answer {
        HostAnswer::Failed(why) => why,
        _ => "the app gave another answer than was asked for".into(),
    }
}

impl State {
    pub(crate) fn ask(&self, wanted: HostCall) -> wasmtime::Result<(HostAnswer, Vec<u8>)> {
        self.app.ask(wanted, Vec::new())
    }

    pub(crate) fn nothing(&self, wanted: HostCall) -> Answer<()> {
        Ok(match self.ask(wanted)?.0 {
            HostAnswer::Done => Ok(()),
            other => Err(odd(other)),
        })
    }

    pub(crate) fn text(&self, wanted: HostCall) -> Answer<String> {
        Ok(match self.ask(wanted)?.0 {
            HostAnswer::Text(text) => Ok(text),
            other => Err(odd(other)),
        })
    }

    fn maybe(&self, wanted: HostCall) -> Answer<Option<String>> {
        Ok(match self.ask(wanted)?.0 {
            HostAnswer::Maybe(text) => Ok(text),
            other => Err(odd(other)),
        })
    }

    fn release(&self, wanted: HostCall) -> Answer<github::GithubRelease> {
        Ok(match self.ask(wanted)?.0 {
            HostAnswer::Release(release) => Ok(github::GithubRelease {
                version: release.version,
                assets: release
                    .assets
                    .into_iter()
                    .map(|asset| github::GithubReleaseAsset {
                        name: asset.name,
                        download_url: asset.url,
                    })
                    .collect(),
            }),
            other => Err(odd(other)),
        })
    }

    fn respond(&self, request: http_client::HttpRequest) -> Answer<http_client::HttpResponse> {
        let wanted = HostCall::Fetch {
            method: match request.method {
                http_client::HttpMethod::Get => HttpMethod::Get,
                http_client::HttpMethod::Head => HttpMethod::Head,
                http_client::HttpMethod::Post => HttpMethod::Post,
                http_client::HttpMethod::Put => HttpMethod::Put,
                http_client::HttpMethod::Delete => HttpMethod::Delete,
                http_client::HttpMethod::Options => HttpMethod::Options,
                http_client::HttpMethod::Patch => HttpMethod::Patch,
            },
            url: request.url,
            headers: request.headers,
            redirects: match request.redirect_policy {
                http_client::RedirectPolicy::NoFollow => Redirects::None,
                http_client::RedirectPolicy::FollowLimit(most) => Redirects::UpTo(most),
                http_client::RedirectPolicy::FollowAll => Redirects::All,
            },
        };
        let (answer, body) = self.app.ask(wanted, request.body.unwrap_or_default())?;
        Ok(match answer {
            HostAnswer::Response { headers } => Ok(http_client::HttpResponse { headers, body }),
            other => Err(odd(other)),
        })
    }

    pub(crate) fn download(&self, url: String, path: String, archive: Archive) -> Answer<()> {
        self.nothing(HostCall::Download { url, path, archive })
    }

    pub(crate) fn status(&self, server: String, status: Status) -> wasmtime::Result<()> {
        self.ask(HostCall::Status { server, status }).map(drop)
    }

    pub(crate) fn read_project(&self, path: String) -> Answer<String> {
        let (answer, body) = self.ask(HostCall::ReadProject { path })?;
        Ok(match answer {
            HostAnswer::Bytes => String::from_utf8(body).map_err(|_| "the file is not UTF-8".into()),
            other => Err(odd(other)),
        })
    }

    pub(crate) fn which(&self, name: String) -> wasmtime::Result<Option<String>> {
        Ok(self.maybe(HostCall::Which { name })?.unwrap_or(None))
    }

    pub(crate) fn environment(&self) -> wasmtime::Result<Vec<(String, String)>> {
        Ok(match self.ask(HostCall::Environment)?.0 {
            HostAnswer::Environment(all) => all,
            _ => Vec::new(),
        })
    }
}

impl github::Host for State {
    fn latest_github_release(
        &mut self,
        repository: String,
        options: github::GithubReleaseOptions,
    ) -> Answer<github::GithubRelease> {
        self.release(HostCall::LatestRelease {
            repository,
            require_assets: options.require_assets,
            pre_release: options.pre_release,
        })
    }

    fn github_release_by_tag_name(&mut self, repository: String, tag: String) -> Answer<github::GithubRelease> {
        self.release(HostCall::ReleaseByTag { repository, tag })
    }
}

impl nodejs::Host for State {
    fn node_binary_path(&mut self) -> Answer<String> {
        self.text(HostCall::Node)
    }

    fn npm_package_latest_version(&mut self, package: String) -> Answer<String> {
        self.text(HostCall::NpmLatest { package })
    }

    fn npm_package_installed_version(&mut self, package: String) -> Answer<Option<String>> {
        self.maybe(HostCall::NpmInstalled { package })
    }

    fn npm_install_package(&mut self, package: String, version: String) -> Answer<()> {
        self.nothing(HostCall::NpmInstall { package, version })
    }
}

impl platform::Host for State {
    fn current_platform(&mut self) -> wasmtime::Result<(platform::Os, platform::Architecture)> {
        let processor = if cfg!(target_arch = "aarch64") {
            platform::Architecture::Aarch64
        } else {
            platform::Architecture::X8664
        };
        Ok((platform::Os::Mac, processor))
    }
}

impl process::Host for State {
    fn run_command(&mut self, command: process::Command) -> Answer<process::Output> {
        let wanted = HostCall::Run(ide_extension_wire::Command {
            program: command.command,
            args: command.args,
            env: command.env,
        });
        let (answer, mut body) = self.ask(wanted)?;
        Ok(match answer {
            HostAnswer::Ran { status, output } => {
                let stderr = body.split_off(body.len().min(output as usize));
                Ok(process::Output {
                    status,
                    stdout: body,
                    stderr,
                })
            }
            other => Err(odd(other)),
        })
    }
}

impl http_client::Host for State {
    fn fetch(&mut self, request: http_client::HttpRequest) -> Answer<http_client::HttpResponse> {
        self.respond(request)
    }

    fn fetch_stream(&mut self, request: http_client::HttpRequest) -> Answer<Resource<Chunks>> {
        Ok(match self.respond(request)? {
            Ok(response) => Ok(self.table.push(Chunks(response.body.into_iter()))?),
            Err(why) => Err(why),
        })
    }
}

impl http_client::HostHttpResponseStream for State {
    fn next_chunk(&mut self, stream: Resource<Chunks>) -> Answer<Option<Vec<u8>>> {
        let chunk: Vec<u8> = self.table.get_mut(&stream)?.0.by_ref().take(CHUNK).collect();
        Ok(Ok((!chunk.is_empty()).then_some(chunk)))
    }

    fn drop(&mut self, stream: Resource<Chunks>) -> wasmtime::Result<()> {
        self.table.delete(stream)?;
        Ok(())
    }
}
