//! Delayed hover tooltip state and bounded FIFO toast notification queue.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::ir::{NodeId, Rect};

pub use super::context_menu::{ContextMenuItem, ContextMenuState};

/// Default hover delay before displaying a tooltip overlay.
pub const DEFAULT_TOOLTIP_DELAY_MS: u64 = 500;
/// Default maximum number of visible toast notifications retained in a [`ToastQueue`].
pub const MAX_VISIBLE_TOASTS: usize = 5;

const DEFAULT_TOOLTIP_HEIGHT: f32 = 26.0;
const DEFAULT_TOOLTIP_OFFSET_Y: f32 = 16.0;

/// Delayed hover tooltip controller woken via `ControlFlow::WaitUntil` deadlines.
#[derive(Debug, Clone)]
pub struct TooltipState {
    pub target: Option<NodeId>,
    pub text: Option<String>,
    pub anchor: [f32; 2],
    pub show_at: Option<Instant>,
    pub visible: bool,
    pub delay: Duration,
}

impl Default for TooltipState {
    fn default() -> Self {
        Self {
            target: None,
            text: None,
            anchor: [0.0, 0.0],
            show_at: None,
            visible: false,
            delay: Duration::from_millis(DEFAULT_TOOLTIP_DELAY_MS),
        }
    }
}

impl TooltipState {
    /// Updates tooltip hover state for `target` and schedules display after `self.delay`.
    pub fn on_hover(
        &mut self,
        target: Option<NodeId>,
        tooltip_text: Option<&str>,
        anchor: [f32; 2],
        now: Instant,
    ) -> bool {
        let Some((id, txt)) = target.zip(tooltip_text.filter(|s| !s.is_empty())) else {
            return self.dismiss();
        };
        if self.target == Some(id) && self.text.as_deref() == Some(txt) {
            self.anchor = anchor;
            return false;
        }
        let was_visible = self.visible;
        self.target = Some(id);
        self.text = Some(txt.to_owned());
        self.anchor = anchor;
        self.show_at = Some(now + self.delay);
        self.visible = false;
        was_visible
    }

    /// Reveals the tooltip if its hover-delay deadline has elapsed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.visible
            && let Some(deadline) = self.show_at
            && now >= deadline
        {
            self.visible = true;
            self.show_at = None;
            return true;
        }
        false
    }

    /// Returns the next wakeup deadline while waiting to reveal a hovered tooltip.
    #[must_use]
    pub const fn next_deadline(&self) -> Option<Instant> {
        if self.visible {
            None
        } else {
            self.show_at
        }
    }

    /// Hides any active or pending tooltip.
    pub fn dismiss(&mut self) -> bool {
        let changed = self.visible || self.target.is_some() || self.show_at.is_some();
        let was_visible = self.visible;
        if changed {
            self.target = None;
            self.text = None;
            self.show_at = None;
            self.visible = false;
        }
        was_visible
    }

    /// Computes a clamped tooltip rectangle inside `viewport` when visible.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn bounds(&self, viewport: [f32; 2]) -> Option<Rect> {
        let txt = self.text.as_deref().filter(|_| self.visible)?;
        let width = (txt.chars().count() as f32).mul_add(7.2, 16.0).clamp(40.0, 320.0);
        let vw = viewport[0].max(width);
        let vh = viewport[1].max(DEFAULT_TOOLTIP_HEIGHT);
        let x = self.anchor[0].clamp(0.0, (vw - width).max(0.0));
        let mut y = self.anchor[1] + DEFAULT_TOOLTIP_OFFSET_Y;
        if y + DEFAULT_TOOLTIP_HEIGHT > vh {
            y = (self.anchor[1] - DEFAULT_TOOLTIP_HEIGHT - 8.0).max(0.0);
        }
        Some(Rect {
            x,
            y,
            width,
            height: DEFAULT_TOOLTIP_HEIGHT,
        })
    }
}

/// Visual/semantic severity for toast notifications.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

/// Single toast entry managed by [`ToastQueue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastItem {
    pub id: u64,
    pub title: String,
    pub message: Option<String>,
    pub kind: ToastKind,
    pub expires_at: Option<Instant>,
}

/// Bounded FIFO toast queue with TTL expiry and polite screen-reader announcement tracking.
#[derive(Debug, Clone)]
pub struct ToastQueue {
    items: VecDeque<ToastItem>,
    next_id: u64,
    max_items: usize,
    last_announcement: Option<String>,
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new(MAX_VISIBLE_TOASTS)
    }
}

impl ToastQueue {
    /// Creates a bounded toast queue retaining at most `max_items` active entries.
    #[must_use]
    pub const fn new(max_items: usize) -> Self {
        Self {
            items: VecDeque::new(),
            next_id: 1,
            max_items: if max_items == 0 {
                1
            } else {
                max_items
            },
            last_announcement: None,
        }
    }

    /// Enqueues a toast, evicting the oldest entry if the queue is at capacity.
    pub fn push(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        kind: ToastKind,
        ttl: Option<Duration>,
        now: Instant,
    ) -> u64 {
        let title = title.into();
        let announcement = match &message {
            Some(msg) if !msg.is_empty() => format!("{title}: {msg}"),
            _ => title.clone(),
        };
        while self.items.len() >= self.max_items {
            let _ = self.items.pop_front();
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.items.push_back(ToastItem {
            id,
            title,
            message,
            kind,
            expires_at: ttl.map(|d| now + d),
        });
        self.last_announcement = Some(announcement);
        id
    }

    /// Manually dismisses the toast with `id`.
    pub fn dismiss(&mut self, id: u64) -> bool {
        let prev = self.items.len();
        self.items.retain(|t| t.id != id);
        if self.items.is_empty() {
            self.last_announcement = None;
        }
        self.items.len() != prev
    }

    /// Removes all active toasts.
    pub fn clear(&mut self) -> bool {
        let had = !self.items.is_empty();
        self.items.clear();
        self.last_announcement = None;
        had
    }

    /// Drops any toasts whose TTL deadline has expired at `now`.
    pub fn tick(&mut self, now: Instant) -> bool {
        let prev = self.items.len();
        self.items.retain(|t| t.expires_at.is_none_or(|exp| now < exp));
        if self.items.is_empty() {
            self.last_announcement = None;
        }
        self.items.len() != prev
    }

    /// Returns the earliest expiration deadline across active toasts.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.items.iter().filter_map(|t| t.expires_at).min()
    }

    /// Iterates active toasts in insertion order (oldest to newest).
    pub fn iter(&self) -> impl Iterator<Item = &ToastItem> {
        self.items.iter()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns the latest polite live-region announcement text while active.
    #[must_use]
    pub fn latest_announcement(&self) -> Option<&str> {
        self.last_announcement.as_deref()
    }
}
