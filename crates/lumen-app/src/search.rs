//! Search generation and expected-result-id state machine.

use lumen_core::{CancelToken, CoreError, Hit, SearchRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchTicket {
    pub generation: u64,
    pub expected_id: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SearchFailure {
    Core(CoreError),
    Timeout,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SearchPhase {
    Idle,
    Pending,
    Ready,
    Failed(SearchFailure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcceptOutcome {
    Committed,
    Stale,
}

#[derive(Clone, Debug)]
pub struct SearchController {
    generation: u64,
    expected_id: Option<u64>,
    request: SearchRequest,
    hits: Vec<Hit>,
    phase: SearchPhase,
    cancel: CancelToken,
}

impl Default for SearchController {
    fn default() -> Self {
        Self {
            generation: 0,
            expected_id: None,
            request: SearchRequest::default(),
            hits: Vec::new(),
            phase: SearchPhase::Idle,
            cancel: CancelToken::new(),
        }
    }
}

impl SearchController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new generation and returns the ticket that a worker must carry
    /// back. Every earlier ticket becomes stale immediately.
    pub fn begin(&mut self, request: SearchRequest) -> SearchTicket {
        self.cancel.cancel();
        self.generation = self.generation.wrapping_add(1);
        self.expected_id = Some(self.generation);
        self.request = request;
        self.hits.clear();
        self.phase = SearchPhase::Pending;
        self.cancel = CancelToken::new();
        SearchTicket {
            generation: self.generation,
            expected_id: self.generation,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn expected_id(&self) -> Option<u64> {
        self.expected_id
    }

    pub fn request(&self) -> &SearchRequest {
        &self.request
    }

    pub fn set_request(&mut self, request: SearchRequest) {
        self.request = request;
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    pub fn phase(&self) -> &SearchPhase {
        &self.phase
    }

    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    pub fn is_pending(&self) -> bool {
        matches!(self.phase, SearchPhase::Pending)
    }

    pub fn should_accept(&self, ticket: SearchTicket) -> bool {
        ticket.generation == self.generation && self.expected_id == Some(ticket.expected_id)
    }

    /// Commit results only when both the generation and expected id match.
    pub fn accept(
        &mut self,
        ticket: SearchTicket,
        result: Result<Vec<Hit>, CoreError>,
    ) -> AcceptOutcome {
        if !self.should_accept(ticket) {
            return AcceptOutcome::Stale;
        }
        self.expected_id = None;
        match result {
            Ok(hits) => {
                self.hits = hits;
                self.phase = SearchPhase::Ready;
            }
            Err(CoreError::Cancelled) => {
                self.phase = SearchPhase::Idle;
            }
            Err(error) => {
                self.phase = SearchPhase::Failed(SearchFailure::Core(error));
            }
        }
        AcceptOutcome::Committed
    }

    /// Cancel a pending query without starting a new generation.
    pub fn cancel(&mut self) {
        self.cancel.cancel();
        self.expected_id = None;
        if matches!(self.phase, SearchPhase::Pending) {
            self.phase = SearchPhase::Idle;
        }
    }

    /// Expire a pending query. The stale ticket can no longer commit results.
    pub fn timeout(&mut self) -> bool {
        if !matches!(self.phase, SearchPhase::Pending) {
            return false;
        }
        self.cancel.cancel();
        self.expected_id = None;
        self.phase = SearchPhase::Failed(SearchFailure::Timeout);
        true
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.request = SearchRequest::default();
        self.hits.clear();
        self.phase = SearchPhase::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::{Availability, HitKind};
    use std::path::PathBuf;

    fn hit(id: u64) -> Hit {
        Hit {
            id,
            path: Some(PathBuf::from(format!("/tmp/{id}"))),
            display: format!("hit {id}"),
            subtitle: None,
            kind: HitKind::File,
            score: 1.0,
            matched_by: "name".into(),
            snippet: None,
            pdf_page: None,
            availability: Availability::Verified,
        }
    }

    #[test]
    fn newest_generation_wins() {
        let mut controller = SearchController::new();
        let first = controller.begin(SearchRequest::new("a"));
        let second = controller.begin(SearchRequest::new("ab"));
        assert_eq!(controller.expected_id(), Some(second.expected_id));
        assert_eq!(
            controller.accept(first, Ok(vec![hit(1)])),
            AcceptOutcome::Stale
        );
        assert!(controller.hits().is_empty());
        assert_eq!(
            controller.accept(second, Ok(vec![hit(2)])),
            AcceptOutcome::Committed
        );
        assert_eq!(controller.hits()[0].id, 2);
    }

    #[test]
    fn expected_id_must_match_even_when_generation_matches() {
        let mut controller = SearchController::new();
        let ticket = controller.begin(SearchRequest::new("a"));
        let forged = SearchTicket {
            generation: ticket.generation,
            expected_id: ticket.expected_id + 1,
        };
        assert_eq!(
            controller.accept(forged, Ok(vec![hit(1)])),
            AcceptOutcome::Stale
        );
    }

    #[test]
    fn timeout_rejects_a_late_result() {
        let mut controller = SearchController::new();
        let ticket = controller.begin(SearchRequest::new("slow"));
        assert!(controller.is_pending());
        assert!(controller.timeout());
        assert_eq!(
            controller.accept(ticket, Ok(vec![hit(1)])),
            AcceptOutcome::Stale
        );
        assert_eq!(
            controller.phase(),
            &SearchPhase::Failed(SearchFailure::Timeout)
        );
    }

    #[test]
    fn cancel_invalidates_the_worker_token() {
        let mut controller = SearchController::new();
        let _ticket = controller.begin(SearchRequest::new("cancel"));
        let token = controller.cancel_token().clone();
        controller.cancel();
        assert!(token.is_cancelled());
        assert_eq!(controller.phase(), &SearchPhase::Idle);
    }

    #[test]
    fn cancelled_worker_result_returns_to_idle_without_committing() {
        let mut controller = SearchController::new();
        let ticket = controller.begin(SearchRequest::new("x"));
        controller.accept(ticket, Err(CoreError::Cancelled));
        assert_eq!(controller.phase(), &SearchPhase::Idle);
        assert!(controller.hits().is_empty());
    }
}
