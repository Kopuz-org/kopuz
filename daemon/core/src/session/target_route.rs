//! Which playback target the output belongs on. Connecting to a target is
//! slow and runs outside the session, so picks can finish out of order; the
//! session only hands the engine the latest one.

#[derive(Debug, Default)]
pub(super) struct TargetRoute {
    /// The target picked last, by the id of its link; `None` once the output
    /// was sent home.
    wanted: Option<u64>,
    /// Monotonic generation of the latest pick/home decision, preventing an
    /// out-of-order older pick from overwriting a newer one.
    pick_gen: u64,
    /// The target the engine was last told to play on.
    sent: Option<u64>,
}

impl TargetRoute {
    pub(super) fn pick(&mut self, link: u64, pick_gen: u64) -> bool {
        if pick_gen != 0 && pick_gen < self.pick_gen {
            return false;
        }
        if pick_gen != 0 {
            self.pick_gen = pick_gen;
        }
        self.wanted = Some(link);
        true
    }

    pub(super) fn home(&mut self) {
        self.wanted = None;
        self.sent = None;
    }

    /// False for a connect a newer pick, or a return home, overtook.
    pub(super) fn connected(&mut self, link: u64) -> bool {
        if self.wanted != Some(link) {
            return false;
        }
        self.sent = Some(link);
        true
    }

    /// False for a loss the session already moved past.
    pub(super) fn lost(&mut self, link: u64) -> bool {
        if self.sent != Some(link) {
            return false;
        }
        self.sent = None;
        if self.wanted == Some(link) {
            self.wanted = None;
        }
        true
    }

    /// The engine kept the output on `staying`.
    pub(super) fn refused(&mut self, link: u64, staying: Option<u64>) -> bool {
        if self.sent != Some(link) {
            return false;
        }
        self.sent = staying;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_connect_does_not_override_a_later_pick() {
        let mut route = TargetRoute::default();
        assert!(route.pick(1, 1));
        assert!(route.pick(2, 2));
        assert!(route.connected(2));
        assert!(!route.connected(1), "the older pick finished last");
    }

    #[test]
    fn a_stale_pick_cannot_overwrite_a_newer_pick() {
        let mut route = TargetRoute::default();
        assert!(route.pick(2, 2));
        assert!(!route.pick(1, 1));
        assert!(route.connected(2));
        assert!(!route.connected(1));
    }

    #[test]
    fn a_connect_after_going_home_is_dropped() {
        let mut route = TargetRoute::default();
        route.pick(1, 1);
        route.home();
        assert!(!route.connected(1));
    }

    #[test]
    fn a_loss_reported_after_a_newer_target_took_over_is_stale() {
        let mut route = TargetRoute::default();
        route.pick(1, 1);
        assert!(route.connected(1));
        route.pick(2, 2);
        assert!(route.connected(2));
        assert!(!route.lost(1));
        assert!(route.lost(2));
        assert!(!route.lost(2), "a loss is reported once");
    }

    #[test]
    fn a_loss_keeps_a_pick_still_connecting() {
        let mut route = TargetRoute::default();
        route.pick(1, 1);
        assert!(route.connected(1));
        route.pick(2, 2);
        assert!(route.lost(1));
        assert!(route.connected(2));
    }

    #[test]
    fn a_refusal_leaves_the_output_on_the_target_it_was_on() {
        let mut route = TargetRoute::default();
        route.pick(1, 1);
        assert!(route.connected(1));
        route.pick(2, 2);
        assert!(route.connected(2));
        assert!(route.refused(2, Some(1)));
        assert!(route.lost(1), "the target still playing can be lost");
    }
}
