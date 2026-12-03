use std::time::Instant;

use mavericks_ipc::session::DesktopState;

use crate::BrokerError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateTransition {
    pub from: DesktopState,
    pub to: DesktopState,
    pub elapsed_ms: u64,
}

/// Explicit session lifecycle state machine enforcing Mavericks security invariants.
#[derive(Debug)]
pub struct SessionStateMachine {
    current: DesktopState,
    last_change: Instant,
    history: Vec<StateTransition>,
}

impl SessionStateMachine {
    pub fn new(initial: DesktopState) -> Self {
        Self {
            current: initial,
            last_change: Instant::now(),
            history: Vec::new(),
        }
    }

    pub fn current(&self) -> DesktopState {
        self.current
    }

    pub fn history(&self) -> &[StateTransition] {
        &self.history
    }

    /// Transitions to `next` if permitted by [`DesktopState::can_transition_to`].
    pub fn transition(&mut self, next: DesktopState) -> Result<StateTransition, BrokerError> {
        if !self.current.can_transition_to(next) {
            return Err(BrokerError::InvalidTransition {
                from: self.current,
                to: next,
            });
        }

        let now = Instant::now();
        let elapsed_ms = now.duration_since(self.last_change).as_millis() as u64;
        let record = StateTransition {
            from: self.current,
            to: next,
            elapsed_ms,
        };
        self.current = next;
        self.last_change = now;
        self.history.push(record);
        tracing::info!(from = ?record.from, to = ?record.to, elapsed_ms = record.elapsed_ms, "session state transition");
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use mavericks_ipc::session::DesktopState;

    use super::SessionStateMachine;
    use crate::BrokerError;

    #[test]
    fn executes_full_login_lock_unlock_lifecycle_and_blocks_bypasses() {
        let mut sm = SessionStateMachine::new(DesktopState::Login);

        // Security invariant: cannot bypass auth directly to Desktop.
        assert!(matches!(
            sm.transition(DesktopState::Desktop),
            Err(BrokerError::InvalidTransition {
                from: DesktopState::Login,
                to: DesktopState::Desktop
            })
        ));

        sm.transition(DesktopState::Authenticating).expect("auth");
        sm.transition(DesktopState::SessionStarting)
            .expect("session starting");
        sm.transition(DesktopState::Desktop).expect("desktop");
        sm.transition(DesktopState::Locking).expect("locking");
        sm.transition(DesktopState::Locked).expect("locked");

        // Security invariant: Locked cannot jump straight to Desktop.
        assert!(matches!(
            sm.transition(DesktopState::Desktop),
            Err(BrokerError::InvalidTransition {
                from: DesktopState::Locked,
                to: DesktopState::Desktop
            })
        ));

        sm.transition(DesktopState::Unlocking).expect("unlocking");
        sm.transition(DesktopState::Desktop).expect("unlocked");
        assert_eq!(sm.current(), DesktopState::Desktop);
        assert_eq!(sm.history().len(), 7);
    }
}
