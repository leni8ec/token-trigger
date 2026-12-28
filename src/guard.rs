use crate::usage::UsageSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    NoRollingWindow,
    LimitReached,
    WindowActive,
    WeeklyExhausted,
    TriggerUnsupported,
}

impl SkipReason {
    pub fn as_str(self) -> &'static str {
        match self {
            SkipReason::NoRollingWindow => "no_rolling_window",
            SkipReason::LimitReached => "limit_reached",
            SkipReason::WindowActive => "window_active",
            SkipReason::WeeklyExhausted => "weekly_exhausted",
            SkipReason::TriggerUnsupported => "trigger_unsupported",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            SkipReason::NoRollingWindow => "this plan has no rolling session window",
            SkipReason::LimitReached => "the provider reports the usage limit reached",
            SkipReason::WindowActive => "the session window is already active",
            SkipReason::WeeklyExhausted => "the weekly limit is exhausted",
            SkipReason::TriggerUnsupported => {
                "triggering is not supported for this provider or auth mode"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eligibility {
    Eligible,
    Skipped(SkipReason),
}

impl Eligibility {
    pub fn is_eligible(self) -> bool {
        matches!(self, Eligibility::Eligible)
    }

    pub fn reason(self) -> Option<SkipReason> {
        match self {
            Eligibility::Skipped(r) => Some(r),
            Eligibility::Eligible => None,
        }
    }
}

/// Pure guard evaluation over a normalized usage snapshot.
pub fn evaluate(snapshot: &UsageSnapshot) -> Eligibility {
    let Some(session) = snapshot.session.as_ref() else {
        return Eligibility::Skipped(SkipReason::NoRollingWindow);
    };
    if snapshot.limit_reached || session.limit_reached || session.used_percent >= 100.0 {
        return Eligibility::Skipped(SkipReason::LimitReached);
    }
    if session.anchored {
        return Eligibility::Skipped(SkipReason::WindowActive);
    }
    if let Some(weekly) = snapshot.weekly.as_ref() {
        if weekly.limit_reached || weekly.used_percent >= 100.0 {
            return Eligibility::Skipped(SkipReason::WeeklyExhausted);
        }
    }
    Eligibility::Eligible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::UsageWindow;
    use chrono::Utc;

    fn window(anchored: bool, used: f64, limit_reached: bool) -> UsageWindow {
        UsageWindow {
            kind: "session".into(),
            window_seconds: 18000,
            used_percent: used,
            resets_at: if anchored { Some(Utc::now()) } else { None },
            anchored,
            limit_reached,
        }
    }

    fn snapshot(
        session: Option<UsageWindow>,
        weekly: Option<UsageWindow>,
        limit: bool,
    ) -> UsageSnapshot {
        UsageSnapshot {
            provider: "codex".into(),
            plan: Some("plus".into()),
            fetched_at: Utc::now(),
            limit_reached: limit,
            session,
            weekly,
            monthly: None,
            scoped: vec![],
        }
    }

    #[test]
    fn no_session_is_no_rolling_window() {
        assert_eq!(
            evaluate(&snapshot(None, None, false)),
            Eligibility::Skipped(SkipReason::NoRollingWindow)
        );
    }

    #[test]
    fn idle_session_is_eligible() {
        let weekly = UsageWindow {
            kind: "weekly".into(),
            used_percent: 40.0,
            ..window(true, 40.0, false)
        };
        assert_eq!(
            evaluate(&snapshot(
                Some(window(false, 0.0, false)),
                Some(weekly),
                false
            )),
            Eligibility::Eligible
        );
    }

    #[test]
    fn active_session_skips() {
        assert_eq!(
            evaluate(&snapshot(Some(window(true, 34.0, false)), None, false)),
            Eligibility::Skipped(SkipReason::WindowActive)
        );
    }

    #[test]
    fn limit_and_weekly_exhaustion_skip() {
        assert_eq!(
            evaluate(&snapshot(Some(window(false, 100.0, false)), None, false)),
            Eligibility::Skipped(SkipReason::LimitReached)
        );
        let weekly = UsageWindow {
            kind: "weekly".into(),
            used_percent: 100.0,
            ..window(true, 100.0, false)
        };
        assert_eq!(
            evaluate(&snapshot(
                Some(window(false, 0.0, false)),
                Some(weekly),
                false
            )),
            Eligibility::Skipped(SkipReason::WeeklyExhausted)
        );
    }
}
