use log::{error, info, warn};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FAILURE_THRESHOLD: u32 = 3;
const RECOVERY_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, PartialEq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug)]
struct CircuitBreakerInner {
    state: CircuitState,
    failure_count: u32,
    last_failure_time: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct CircuitBreaker {
    inner: Arc<Mutex<CircuitBreakerInner>>,
    name: String,
}

#[derive(Debug)]
pub enum CircuitBreakerError {
    Open,
    CallFailed(String),
}

impl CircuitBreaker {
    pub fn new(name: &str) -> Self {
        CircuitBreaker {
            inner: Arc::new(Mutex::new(CircuitBreakerInner {
                state: CircuitState::Closed,
                failure_count: 0,
                last_failure_time: None,
            })),
            name: name.to_string(),
        }
    }

    pub async fn call<F, Fut, T>(&self, f: F) -> Result<T, CircuitBreakerError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, String>>,
    {
        // Check availability and possibly transition OPEN -> HALF_OPEN
        {
            let mut inner = self.inner.lock().unwrap();
            match inner.state {
                CircuitState::Open => {
                    let timed_out = inner
                        .last_failure_time
                        .map(|t| t.elapsed() >= Duration::from_secs(RECOVERY_TIMEOUT_SECS))
                        .unwrap_or(false);

                    if timed_out {
                        warn!(
                            "CircuitBreaker[{}]: recovery timeout elapsed, transitioning OPEN -> HALF_OPEN",
                            self.name
                        );
                        inner.state = CircuitState::HalfOpen;
                    } else {
                        warn!(
                            "CircuitBreaker[{}]: circuit is OPEN, rejecting call",
                            self.name
                        );
                        return Err(CircuitBreakerError::Open);
                    }
                }
                CircuitState::Closed | CircuitState::HalfOpen => {}
            }
        }

        // Execute the wrapped call
        let result = f().await;

        match result {
            Ok(value) => {
                self.record_success();
                Ok(value)
            }
            Err(msg) => {
                self.record_failure();
                Err(CircuitBreakerError::CallFailed(msg))
            }
        }
    }

    fn record_success(&self) {
        let mut inner = self.inner.lock().unwrap();
        let prev_state = inner.state.clone();
        inner.failure_count = 0;
        inner.state = CircuitState::Closed;
        inner.last_failure_time = None;
        if prev_state != CircuitState::Closed {
            info!(
                "CircuitBreaker[{}]: call succeeded, transitioning {:?} -> CLOSED",
                self.name, prev_state
            );
        }
    }

    fn record_failure(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.failure_count += 1;
        if inner.failure_count >= FAILURE_THRESHOLD {
            let prev_state = inner.state.clone();
            inner.state = CircuitState::Open;
            inner.last_failure_time = Some(Instant::now());
            error!(
                "CircuitBreaker[{}]: failure threshold reached ({}/{}), transitioning {:?} -> OPEN",
                self.name, inner.failure_count, FAILURE_THRESHOLD, prev_state
            );
        } else {
            warn!(
                "CircuitBreaker[{}]: recorded failure {}/{}",
                self.name, inner.failure_count, FAILURE_THRESHOLD
            );
        }
    }

    fn is_available(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        match inner.state {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open => inner
                .last_failure_time
                .map(|t| t.elapsed() >= Duration::from_secs(RECOVERY_TIMEOUT_SECS))
                .unwrap_or(false),
        }
    }
}
