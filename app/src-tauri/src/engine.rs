//! Runs the engine behind the window and tells the window how it is doing.

use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs::{File, TryLockError},
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};
use torboard_engine::{
    Connect, Member, Role, Session,
    member::{Summary, Timing},
    session::my_id,
};
use torboard_store::Home;

/// Quitting should not wait long for the network.
const STOP_WITHIN: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Starting,
    Running {
        /// Computers connected right now.
        connected: usize,
        /// The part of the account's ID that people compare. Empty without an account.
        account: Option<String>,
        folder: PathBuf,
    },
    Failed {
        problem: String,
    },
}

pub struct Engine {
    folder: PathBuf,
    member: OnceLock<Arc<Member>>,
    problem: OnceLock<String>,
    seen: OnceLock<()>,
}

/// Two apps in one folder would share a network identity and confuse everyone
/// who talks to them. The command-line tool is not affected.
fn only_one(home: &Home) -> Result<File> {
    let file = File::create(home.path().join("app.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => anyhow::bail!("TorBoard is already open in another window."),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

impl Engine {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, member: OnceLock::new(), problem: OnceLock::new(), seen: OnceLock::new() }
    }

    /// Goes online and stays there until the app closes.
    pub async fn run(&self, connect: Connect) {
        let problem = match self.serve(connect).await {
            Ok(()) => "The network stopped.".to_owned(),
            Err(error) => format!("{error:#}"),
        };
        tracing::error!(problem, "the engine is not running");
        _ = self.problem.set(problem);
    }

    async fn serve(&self, connect: Connect) -> Result<()> {
        let home = Home::open(&self.folder).with_context(|| format!("Cannot use {}", self.folder.display()))?;
        let _lock = only_one(&home)?;
        let sync_every = Timing::default().sync_every;
        let role = Role::Resident { port: 0, public: vec![], sync_every, torrent_port: 0 };
        let Session { member, incoming } = Session::start(&home, &connect, role).await?;
        _ = self.member.set(member.clone());
        tokio::join!(member.clone().run(incoming), member.enter(None));
        Ok(())
    }

    pub async fn status(&self) -> Status {
        if let Some(problem) = self.problem.get() {
            return Status::Failed { problem: problem.clone() };
        }
        let Some(member) = self.member.get() else { return Status::Starting };
        if self.seen.set(()).is_ok() {
            // The test on each operating system waits for this line.
            tracing::info!("the window is connected to the running engine");
        }
        let account = Home::open(&self.folder).ok().and_then(|home| my_id(&home).ok().flatten());
        // Two computers can have several connections between them.
        let peers: HashSet<_> = member.network().connections().await.into_iter().map(|c| c.peer).collect();
        Status::Running { connected: peers.len(), account: account.map(|id| id.tag()), folder: self.folder.clone() }
    }

    pub fn communities(&self) -> Vec<Summary> {
        self.member.get().map(|m| m.communities()).unwrap_or_default()
    }

    pub async fn stop(&self) {
        if let Some(torrents) = self.member.get().and_then(|m| m.torrents()) {
            _ = tokio::time::timeout(STOP_WITHIN, torrents.stop()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use torboard_core::{Account, Time, record::Genesis};
    use torboard_engine::Replica;

    /// Nothing in these tests goes beyond this computer.
    fn alone() -> Connect {
        Connect { dht: false, local: false, ..Default::default() }
    }

    fn start(folder: &std::path::Path) -> Arc<Engine> {
        let engine = Arc::new(Engine::new(folder.into()));
        let running = engine.clone();
        tokio::spawn(async move { running.run(alone()).await });
        engine
    }

    async fn settled(engine: &Engine) -> Status {
        for _ in 0..200 {
            match engine.status().await {
                Status::Starting => tokio::time::sleep(Duration::from_millis(50)).await,
                status => return status,
            }
        }
        panic!("still starting after 10 seconds");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shows_a_community_made_by_the_command_line_tool() {
        let folder = tempfile::tempdir().unwrap();
        let engine = start(folder.path());
        assert!(matches!(settled(&engine).await, Status::Running { account: None, .. }));
        assert_eq!(engine.communities(), []);

        let home = Home::open(folder.path()).unwrap();
        let (account, _) = Account::create();
        home.save_secret("account.key", &account.secret()).unwrap();
        let genesis = Genesis {
            name: "Linux".into(),
            description: "All about Linux".into(),
            founder: account.id(),
            post_seconds: 0,
            join_minutes: 0,
            new_account_posts_per_day: 10,
            forked_from: None,
            nonce: "00".repeat(16),
        };
        Replica::found(&home, &account, genesis, Time::now()).unwrap();
        for _ in 0..100 {
            if !engine.communities().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(engine.communities()[0].name, "Linux");
        let Status::Running { account: shown, .. } = engine.status().await else { panic!("stopped") };
        assert_eq!(shown, Some(account.id().tag()));
        engine.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_app_in_the_same_folder_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let first = start(folder.path());
        assert!(matches!(settled(&first).await, Status::Running { .. }));
        let second = start(folder.path());
        let Status::Failed { problem } = settled(&second).await else { panic!("two apps are running") };
        assert!(problem.contains("already open"), "{problem}");
        first.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_that_cannot_be_used_is_reported() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(matches!(settled(&start(&file)).await, Status::Failed { .. }));
    }
}
