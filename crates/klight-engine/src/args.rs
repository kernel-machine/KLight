//! Command line arguments (no extra dependency needed for this handful).

use std::net::SocketAddr;
use std::path::PathBuf;

use klight_api::{Permission, TokenGrant};

pub const USAGE: &str = "usage: klight-engine [options]
  --show <file>         show file (default: show.klight.json)
  --show-pointer-source <file>  supervisor-managed path for restarts
  --restore             restore the saved runtime state of the show
  --state-dir <dir>     keep the backups, runtime state and sandbox log of the
                        shows here, one folder each, instead of beside the show
                        file (default: beside the show file)
  --keep-tempo-source   with --restore, keep the chosen tempo source instead of
                        starting on Tap (used by the supervisor after a crash)
  --bind <addr:port>    API address (default: 0.0.0.0:9400)
  --ui <dir>            web UI directory served to remote clients
  --fixtures <dir>      .qxf directory (repeatable; default: fixtures)
  --user-fixtures <dir> user fixture definitions (JSON), saved by the fixture
                        editor; wins over --fixtures (default: none, editor off)
  --settings <file>     the application's settings (global, kept between runs;
                        default: not saved)
  --profiles <dir>      controller profiles (default: profiles/controllers)
  --qlcplus-profiles <dir>  QLC+ input profiles, .qxi (default: profiles/qlcplus)
  --user-profiles <dir> controller profiles made by the user (created if missing;
                        a profile here replaces a shipped one with the same id)
  --check-profiles <path>  validate a profile file or directory, print the bytes it sends
                        (with --qlcplus-profiles: also how the QLC+ ones convert), then exit
  --token <tok>[:perm]  remote client token; perm = full|playback|readonly (repeatable)
  --log-dir <dir>       write rotating log files to this directory
  --crash-dir <dir>     leave a crash record here when the engine panics (and
                        read the reports from here; default: none)
  --exit-on-stdin-close shut down cleanly when stdin closes (used by the supervisor)";

#[derive(Debug, Clone)]
pub struct Args {
    pub show: PathBuf,
    pub show_pointer_source: Option<PathBuf>,
    pub restore: bool,
    pub state_dir: Option<PathBuf>,
    pub keep_tempo_source: bool,
    pub bind: SocketAddr,
    pub ui_dir: Option<PathBuf>,
    pub fixture_dirs: Vec<PathBuf>,
    pub user_fixtures_dir: Option<PathBuf>,
    pub settings_file: Option<PathBuf>,
    pub profiles_dir: PathBuf,
    pub qlcplus_profiles_dir: PathBuf,
    pub user_profiles_dir: Option<PathBuf>,
    pub check_profiles: Option<PathBuf>,
    pub tokens: Vec<TokenGrant>,
    pub log_dir: Option<PathBuf>,
    pub crash_dir: Option<PathBuf>,
    pub exit_on_stdin_close: bool,
}

impl Args {
    pub fn parse(mut it: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut a = Args {
            show: PathBuf::from("show.klight.json"),
            show_pointer_source: None,
            restore: false,
            state_dir: None,
            keep_tempo_source: false,
            bind: SocketAddr::from(([0, 0, 0, 0], 9400)),
            ui_dir: None,
            fixture_dirs: Vec::new(),
            user_fixtures_dir: None,
            settings_file: None,
            profiles_dir: PathBuf::from("profiles/controllers"),
            qlcplus_profiles_dir: PathBuf::from("profiles/qlcplus"),
            user_profiles_dir: None,
            check_profiles: None,
            tokens: Vec::new(),
            log_dir: None,
            crash_dir: None,
            exit_on_stdin_close: false,
        };
        while let Some(flag) = it.next() {
            let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
            match flag.as_str() {
                "--show" => a.show = PathBuf::from(value("--show")?),
                "--show-pointer-source" => {
                    a.show_pointer_source = Some(PathBuf::from(value("--show-pointer-source")?))
                }
                "--restore" => a.restore = true,
                "--state-dir" => a.state_dir = Some(PathBuf::from(value("--state-dir")?)),
                "--keep-tempo-source" => a.keep_tempo_source = true,
                "--exit-on-stdin-close" => a.exit_on_stdin_close = true,
                "--bind" => {
                    a.bind = value("--bind")?
                        .parse()
                        .map_err(|e| format!("--bind: {e}"))?
                }
                "--ui" => a.ui_dir = Some(PathBuf::from(value("--ui")?)),
                "--fixtures" => a.fixture_dirs.push(PathBuf::from(value("--fixtures")?)),
                "--user-fixtures" => {
                    a.user_fixtures_dir = Some(PathBuf::from(value("--user-fixtures")?))
                }
                "--settings" => a.settings_file = Some(PathBuf::from(value("--settings")?)),
                "--profiles" => a.profiles_dir = PathBuf::from(value("--profiles")?),
                "--qlcplus-profiles" => {
                    a.qlcplus_profiles_dir = PathBuf::from(value("--qlcplus-profiles")?)
                }
                "--user-profiles" => {
                    a.user_profiles_dir = Some(PathBuf::from(value("--user-profiles")?))
                }
                "--check-profiles" => {
                    a.check_profiles = Some(PathBuf::from(value("--check-profiles")?))
                }
                "--log-dir" => a.log_dir = Some(PathBuf::from(value("--log-dir")?)),
                "--crash-dir" => a.crash_dir = Some(PathBuf::from(value("--crash-dir")?)),
                "--token" => {
                    let v = value("--token")?;
                    let (token, perm) = v.split_once(':').unwrap_or((v.as_str(), "full"));
                    let permission = match perm {
                        "full" => Permission::Full,
                        "playback" => Permission::PlaybackOnly,
                        "readonly" => Permission::ReadOnly,
                        other => return Err(format!("unknown permission '{other}'")),
                    };
                    if token.len() < 4 {
                        return Err("tokens must be at least 4 characters".into());
                    }
                    a.tokens.push(TokenGrant {
                        token: token.to_owned(),
                        permission,
                    });
                }
                "-h" | "--help" => return Err("help requested".into()),
                other => return Err(format!("unknown argument '{other}'")),
            }
        }
        if a.fixture_dirs.is_empty() {
            a.fixture_dirs.push(PathBuf::from("fixtures"));
        }
        Ok(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags() {
        let a = Args::parse(
            ["--show", "a.json", "--restore", "--token", "abcd:playback"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert_eq!(a.show, PathBuf::from("a.json"));
        assert!(a.restore);
        assert!(!a.keep_tempo_source);
        assert_eq!(a.tokens[0].permission, Permission::PlaybackOnly);
        assert!(a.check_profiles.is_none());
        assert!(a.user_profiles_dir.is_none());
        let u = Args::parse(["--user-profiles", "mine"].into_iter().map(String::from)).unwrap();
        assert_eq!(u.user_profiles_dir, Some(PathBuf::from("mine")));
        let c = Args::parse(["--check-profiles", "p.toml"].into_iter().map(String::from)).unwrap();
        assert_eq!(c.check_profiles, Some(PathBuf::from("p.toml")));
        assert!(Args::parse(["--check-profiles"].into_iter().map(String::from)).is_err());
        let d = Args::parse(["--crash-dir", "c"].into_iter().map(String::from)).unwrap();
        assert_eq!(d.crash_dir, Some(PathBuf::from("c")));
        assert!(Args::parse(["--crash-dir"].into_iter().map(String::from)).is_err());
        assert!(Args::parse(["--bogus"].into_iter().map(String::from)).is_err());
    }
}
