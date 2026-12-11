//! One caller's sessions: at most one running, and the earlier ones it may
//! still inspect, resume or archive. [`crate::callers`] keeps one of these
//! per conversation, so a caller never finds another's session here.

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
    /// A `repl` left bindings here, which end with the session.
    pub scripted: bool,
    /// Messages for after this run.
    pub queue: Vec<String>,
    /// The client's runs before this one in the thread, oldest first.
    earlier: Vec<String>,
    /// Why jaal-ai didn't take this run.
    pub error: Option<String>,
}

impl Session {
    pub fn new(thread: String, run: String, delegated: bool) -> Self {
        Self {
            thread,
            run,
            delegated,
            scripted: false,
            queue: Vec::new(),
            earlier: Vec::new(),
            error: None,
        }
    }

    pub fn has_run(&self, run: &str) -> bool {
        self.run == run || self.earlier.iter().any(|earlier| earlier == run)
    }

    /// Every run, including ones that never started: jaal-ai may have stored
    /// one before it failed, and it must not pass for the user's own.
    fn runs(&self) -> Vec<String> {
        let mut runs = self.earlier.clone();
        runs.push(self.run.clone());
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

    /// The running session, if the client drives its tabs.
    pub fn driven_mut(&mut self) -> Option<&mut Session> {
        self.active.as_mut().filter(|session| !session.delegated)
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
            return Err("Another session is running. Wait for it, or stop it if it is yours");
        }
        if resume.is_some_and(|thread| !self.find(thread).is_some_and(|past| past.delegated)) {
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
            .map(Session::runs)
            .unwrap_or_default()
    }

    /// Records a run jaal-ai didn't take, so `session inspect` reports the
    /// failure and not the run before it.
    /// A session archived meanwhile stays archived.
    pub fn lose(&mut self, thread: &str, run: &str, error: &str) {
        if self.find(thread).is_none() {
            return;
        }
        self.active.take_if(|active| active.run == run);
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
    fn a_session_knows_every_run_of_its_client() {
        let mut sessions = Sessions::default();
        for run in ["r1", "r2"] {
            sessions.begin(session("task", run, true));
            sessions.end();
        }
        let found = sessions.find("task").unwrap();
        assert!(found.has_run("r1") && found.has_run("r2"));
        assert!(!found.has_run("the user's run"));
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
        assert!(sessions.can_delegate(Some("task")).is_ok());

        sessions.begin(session("task", "r3", true));
        sessions.end();
        let found = sessions.find("task").unwrap();
        assert_eq!(found.error, None);
        assert!(found.has_run("r2"), "jaal-ai may have stored it");

        sessions.begin(session("new", "r4", true));
        sessions.end();
        sessions.lose("new", "r4", "jaal AI stopped");
        assert!(sessions.find("new").unwrap().error.is_some());
        assert!(sessions.can_delegate(Some("new")).is_ok());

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
