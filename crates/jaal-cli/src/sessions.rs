//! One client's sessions: at most one running, and the earlier ones it may
//! still inspect, resume or archive. The UI keeps one of these per paired
//! client, so a client never finds another's session here.

/// Earlier sessions a client can still reach.
const PAST: usize = 32;
/// Messages `session queue` holds for one run.
const QUEUE: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub thread: String,
    /// The client's latest run in the thread. Replies come from this run
    /// alone, because the user may go on chatting in the same thread.
    pub run: String,
    /// An `exec` run by jaal's own agent, not a client driving tabs.
    pub delegated: bool,
    /// Messages for after this run.
    pub queue: Vec<String>,
    /// The client's runs before this one in the thread, oldest first.
    earlier: Vec<String>,
    /// Why this run never started.
    pub error: Option<String>,
}

impl Session {
    pub fn new(thread: String, run: String, delegated: bool) -> Self {
        Self {
            thread,
            run,
            delegated,
            queue: Vec::new(),
            earlier: Vec::new(),
            error: None,
        }
    }

    pub fn has_run(&self, run: &str) -> bool {
        self.run == run || self.earlier.iter().any(|earlier| earlier == run)
    }

    /// The client's last run that reached jaal's agent.
    pub fn last_started(&self) -> Option<&str> {
        match self.error {
            Some(_) => self.earlier.last().map(String::as_str),
            None => Some(&self.run),
        }
    }

    fn started(&self) -> Vec<String> {
        let mut runs = self.earlier.clone();
        if self.error.is_none() {
            runs.push(self.run.clone());
        }
        runs
    }
}

#[derive(Default)]
pub struct Sessions {
    active: Option<Session>,
    past: Vec<Session>,
}

impl Sessions {
    pub fn active(&self) -> Option<&Session> {
        self.active.as_ref()
    }

    pub fn active_on(&self, thread: &str) -> Option<&Session> {
        self.active().filter(|session| session.thread == thread)
    }

    pub fn is_active_run(&self, run: &str) -> bool {
        self.active().is_some_and(|session| session.run == run)
    }

    /// The client's session on `thread`, running or not.
    pub fn find(&self, thread: &str) -> Option<&Session> {
        self.active_on(thread)
            .or_else(|| self.past.iter().find(|past| past.thread == thread))
    }

    /// The running session, then the earlier ones, newest first.
    pub fn list(&self) -> impl Iterator<Item = &Session> {
        let past = self
            .past
            .iter()
            .rev()
            .filter(|past| self.active_on(&past.thread).is_none());
        self.active().into_iter().chain(past)
    }

    /// Whether an `exec` may start, in a new thread or in `resume`.
    pub fn can_delegate(&self, resume: Option<&str>) -> Result<(), &'static str> {
        if self.active.is_some() {
            return Err("Stop the current session before delegating a task");
        }
        let resumable = |past: &Session| past.delegated && past.last_started().is_some();
        if resume.is_some_and(|thread| !self.find(thread).is_some_and(resumable)) {
            return Err("Unknown exec session");
        }
        Ok(())
    }

    pub fn begin(&mut self, mut session: Session) {
        session.earlier = self.runs_on(&session.thread);
        self.active = Some(session);
    }

    fn runs_on(&self, thread: &str) -> Vec<String> {
        self.past
            .iter()
            .find(|past| past.thread == thread)
            .map(Session::started)
            .unwrap_or_default()
    }

    /// Forgets a run that never started. An earlier session on the same
    /// thread stays as it was.
    pub fn cancel(&mut self, run: &str) {
        if self.is_active_run(run) {
            self.active = None;
        }
    }

    /// Records a run that never started after its caller was told it would,
    /// so `session inspect` reports the failure and not the run before it.
    /// A session archived meanwhile stays archived.
    pub fn lose(&mut self, thread: &str, run: &str, error: &str) {
        if self.find(thread).is_none() {
            return;
        }
        self.cancel(run);
        let mut lost = Session::new(thread.into(), run.into(), true);
        lost.earlier = self.runs_on(thread);
        lost.earlier.retain(|earlier| earlier != run);
        lost.error = Some(error.into());
        self.remember(lost);
    }

    /// Ends the running session, drops its queue and keeps it reachable.
    pub fn end(&mut self) -> Option<Session> {
        let mut session = self.active.take()?;
        session.queue.clear();
        self.remember(session.clone());
        Some(session)
    }

    fn remember(&mut self, session: Session) {
        self.past.retain(|past| past.thread != session.thread);
        self.past.push(session);
        if self.past.len() > PAST {
            self.past.remove(0);
        }
    }

    /// Ends `run` and returns the messages that follow it. A run that failed
    /// or was interrupted drops them: each was written to follow its answer.
    pub fn finish(&mut self, run: &str, completed: bool) -> Vec<String> {
        if !self.is_active_run(run) {
            return Vec::new();
        }
        let queue = self
            .active
            .as_mut()
            .map(|session| std::mem::take(&mut session.queue));
        self.end();
        queue.filter(|_| completed).unwrap_or_default()
    }

    /// Queues `text` after the running `exec` and returns the queue's length.
    pub fn queue(&mut self, thread: &str, text: String) -> Result<usize, &'static str> {
        if self.find(thread).is_none() {
            return Err("Unknown outside session");
        }
        let Some(active) = self
            .active
            .as_mut()
            .filter(|session| session.thread == thread)
        else {
            return Err("This session has ended. Use session resume");
        };
        if !active.delegated {
            return Err("Queue works on exec sessions. Use session steer");
        }
        if active.queue.len() >= QUEUE {
            return Err("This session already has 8 queued messages");
        }
        active.queue.push(text);
        Ok(active.queue.len())
    }

    pub fn forget(&mut self, thread: &str) {
        self.past.retain(|past| past.thread != thread);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(thread: &str, run: &str, delegated: bool) -> Session {
        Session::new(thread.into(), run.into(), delegated)
    }

    fn threads(sessions: &Sessions) -> Vec<&str> {
        sessions
            .list()
            .map(|session| session.thread.as_str())
            .collect()
    }

    #[test]
    fn a_client_reaches_only_its_own_sessions_and_resumes_only_exec_ones() {
        let mut sessions = Sessions::default();
        sessions.begin(session("driven", "r1", false));
        assert!(sessions.can_delegate(None).is_err(), "one runs at a time");
        sessions.end();
        assert!(sessions.can_delegate(None).is_ok());
        assert!(sessions.can_delegate(Some("driven")).is_err());
        assert!(sessions.can_delegate(Some("another client's")).is_err());
        assert!(sessions.find("another client's").is_none());

        sessions.begin(session("task", "r2", true));
        sessions.end();
        assert!(sessions.can_delegate(Some("task")).is_ok());
        assert_eq!(threads(&sessions), ["task", "driven"]);

        sessions.begin(session("task", "r3", true));
        assert_eq!(threads(&sessions), ["task", "driven"], "listed once");
        assert_eq!(
            sessions.find("task").map(|found| found.run.as_str()),
            Some("r3")
        );

        sessions.end();
        sessions.forget("task");
        assert!(sessions.can_delegate(Some("task")).is_err());
    }

    #[test]
    fn a_resume_that_never_started_keeps_the_earlier_run() {
        let mut sessions = Sessions::default();
        sessions.begin(session("task", "r1", true));
        sessions.end();
        sessions.begin(session("task", "r2", true));
        sessions.cancel("r1");
        assert!(
            sessions.is_active_run("r2"),
            "only its own run is cancelled"
        );
        sessions.cancel("r2");
        assert_eq!(
            sessions.find("task").map(|found| found.run.as_str()),
            Some("r1")
        );
    }

    #[test]
    fn a_session_knows_every_run_of_its_client() {
        let mut sessions = Sessions::default();
        for run in ["r1", "r2"] {
            sessions.begin(session("task", run, true));
            sessions.end();
        }
        let found = sessions.find("task").unwrap();
        assert!(found.has_run("r1") && found.has_run("r2"));
        assert!(!found.has_run("the user's run"));
        assert_eq!(found.last_started(), Some("r2"));
    }

    #[test]
    fn a_lost_run_is_reported_and_the_session_can_still_resume() {
        let mut sessions = Sessions::default();
        sessions.begin(session("task", "r1", true));
        sessions.end();
        sessions.begin(session("task", "r2", true));
        sessions.lose("task", "r2", "jaal AI stopped");
        assert!(sessions.active().is_none());
        let found = sessions.find("task").unwrap();
        assert_eq!(found.error.as_deref(), Some("jaal AI stopped"));
        assert!(found.has_run("r1") && found.has_run("r2"));
        assert_eq!(found.last_started(), Some("r1"));
        assert!(sessions.can_delegate(Some("task")).is_ok());

        sessions.begin(session("task", "r3", true));
        sessions.end();
        let found = sessions.find("task").unwrap();
        assert_eq!(found.error, None);
        assert!(!found.has_run("r2"), "it never ran");

        sessions.begin(session("new", "r4", true));
        sessions.end();
        sessions.lose("new", "r4", "jaal AI stopped");
        assert_eq!(sessions.find("new").unwrap().last_started(), None);
        assert!(sessions.can_delegate(Some("new")).is_err());

        sessions.forget("new");
        sessions.lose("new", "r4", "jaal AI stopped");
        assert!(sessions.find("new").is_none(), "archived meanwhile");
    }

    #[test]
    fn queued_messages_follow_a_finished_run_only() {
        let mut sessions = Sessions::default();
        sessions.begin(session("task", "r1", true));
        assert_eq!(sessions.queue("task", "one".into()), Ok(1));
        assert_eq!(sessions.queue("task", "two".into()), Ok(2));
        assert!(sessions.queue("other", "three".into()).is_err());
        assert_eq!(sessions.finish("r0", true), [""; 0], "not the running one");
        assert_eq!(sessions.finish("r1", true), ["one", "two"]);
        assert!(sessions.queue("task", "late".into()).is_err());

        sessions.begin(session("task", "r2", true));
        assert_eq!(sessions.queue("task", "one".into()), Ok(1));
        assert_eq!(sessions.finish("r2", false), [""; 0]);

        sessions.begin(session("task", "r3", true));
        assert_eq!(sessions.queue("task", "one".into()), Ok(1));
        assert!(sessions.end().is_some_and(|ended| ended.queue.is_empty()));
        assert_eq!(sessions.finish("r3", true), [""; 0], "a stop drops them");
    }

    #[test]
    fn queue_and_history_are_capped() {
        let mut sessions = Sessions::default();
        sessions.begin(session("driven", "r0", false));
        assert!(sessions.queue("driven", "x".into()).is_err());
        sessions.begin(session("task", "r1", true));
        for count in 1..=QUEUE {
            assert_eq!(sessions.queue("task", "x".into()), Ok(count));
        }
        assert!(sessions.queue("task", "x".into()).is_err());
        for index in 0..=PAST {
            sessions.begin(session(&format!("t{index}"), "r", true));
            sessions.end();
        }
        assert_eq!(sessions.list().count(), PAST);
        assert!(sessions.find("t0").is_none());
    }
}
