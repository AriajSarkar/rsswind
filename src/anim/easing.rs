//! CSS easing functions (`cubic-bezier()`, `steps()`, and standard keywords).

/// Step jump timing for CSS `steps(n, start|end|jump-start|jump-end|jump-none|jump-both)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StepPosition {
    /// Jump immediately when the interval starts (`jump-start` / `start`).
    Start,
    /// Hold until the end of each step (`jump-end` / `end`).
    #[default]
    End,
    /// No jump at either endpoint (`jump-none`; requires `count >= 2`).
    JumpNone,
    /// Jump at both start and end (`jump-both`).
    JumpBoth,
}

/// Supported CSS transition and animation timing functions.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum EasingFunction {
    /// Constant velocity `f(t) = t`.
    Linear,
    /// CSS `ease` (`cubic-bezier(0.25, 0.1, 0.25, 1.0)`).
    #[default]
    Ease,
    /// CSS `ease-in` (`cubic-bezier(0.42, 0.0, 1.0, 1.0)`).
    EaseIn,
    /// CSS `ease-out` (`cubic-bezier(0.0, 0.0, 0.58, 1.0)`).
    EaseOut,
    /// CSS `ease-in-out` (`cubic-bezier(0.42, 0.0, 0.58, 1.0)`).
    EaseInOut,
    /// Parametric CSS `cubic-bezier(x1, y1, x2, y2)` with `x1`/`x2` clamped to `0.0..=1.0`.
    CubicBezier(f32, f32, f32, f32),
    /// Discrete CSS `steps(count, position)`.
    Steps(u32, StepPosition),
}

impl EasingFunction {
    /// Parses a CSS timing function keyword or functional notation.
    #[must_use]
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.eq_ignore_ascii_case("linear") {
            return Some(Self::Linear);
        }
        if trimmed.eq_ignore_ascii_case("ease") {
            return Some(Self::Ease);
        }
        if trimmed.eq_ignore_ascii_case("ease-in") {
            return Some(Self::EaseIn);
        }
        if trimmed.eq_ignore_ascii_case("ease-out") {
            return Some(Self::EaseOut);
        }
        if trimmed.eq_ignore_ascii_case("ease-in-out") {
            return Some(Self::EaseInOut);
        }
        if trimmed.eq_ignore_ascii_case("step-start") {
            return Some(Self::Steps(1, StepPosition::Start));
        }
        if trimmed.eq_ignore_ascii_case("step-end") {
            return Some(Self::Steps(1, StepPosition::End));
        }

        if let Some(args) = strip_call(trimmed, "cubic-bezier(") {
            return parse_cubic_bezier(args);
        }
        if let Some(args) = strip_call(trimmed, "steps(") {
            return parse_steps(args);
        }
        None
    }

    /// Evaluates the easing curve for normalized progress `t` in `0.0..=1.0`.
    #[must_use]
    pub fn sample(self, t: f32) -> f32 {
        if !t.is_finite() || t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Self::Linear => t,
            Self::Ease => sample_cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
            Self::EaseIn => sample_cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
            Self::EaseOut => sample_cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Self::EaseInOut => sample_cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
            Self::CubicBezier(x1, y1, x2, y2) => sample_cubic_bezier(x1, y1, x2, y2, t),
            Self::Steps(count, position) => sample_steps(count, position, t),
        }
    }
}

/// Linearly interpolates between `a` and `b` using progress `t`.
#[must_use]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    (b - a).mul_add(t, a)
}

fn strip_call<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    if input.len() <= prefix.len() + 1 || !input.ends_with(')') {
        return None;
    }
    let head = input.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    input.get(prefix.len()..input.len() - 1)
}

fn parse_cubic_bezier(args: &str) -> Option<EasingFunction> {
    let mut parts = args.split(',').map(str::trim);
    let x1: f32 = parts.next()?.parse().ok()?;
    let y1: f32 = parts.next()?.parse().ok()?;
    let x2: f32 = parts.next()?.parse().ok()?;
    let y2: f32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
        return None;
    }
    Some(EasingFunction::CubicBezier(x1.clamp(0.0, 1.0), y1, x2.clamp(0.0, 1.0), y2))
}

fn parse_steps(args: &str) -> Option<EasingFunction> {
    let mut parts = args.split(',').map(str::trim);
    let count: u32 = parts.next()?.parse().ok()?;
    if count == 0 {
        return None;
    }
    let position = match parts.next() {
        None => StepPosition::End,
        Some(raw)
            if raw.eq_ignore_ascii_case("start") || raw.eq_ignore_ascii_case("jump-start") =>
        {
            StepPosition::Start
        }
        Some(raw) if raw.eq_ignore_ascii_case("end") || raw.eq_ignore_ascii_case("jump-end") => {
            StepPosition::End
        }
        Some(raw) if raw.eq_ignore_ascii_case("jump-none") => {
            if count < 2 {
                return None;
            }
            StepPosition::JumpNone
        }
        Some(raw) if raw.eq_ignore_ascii_case("jump-both") => StepPosition::JumpBoth,
        Some(_) => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(EasingFunction::Steps(count, position))
}

fn sample_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, target_x: f32) -> f32 {
    let x1 = f64::from(x1.clamp(0.0, 1.0));
    let x2 = f64::from(x2.clamp(0.0, 1.0));
    let y1 = f64::from(y1);
    let y2 = f64::from(y2);
    let target = f64::from(target_x);

    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let slope_x = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;

    let u = solve_bezier_u(target, sample_x, slope_x);
    #[expect(clippy::cast_possible_truncation, reason = "easing curve outputs unit f32")]
    let y = sample_y(u) as f32;
    y
}

fn solve_bezier_u(target: f64, sample_x: impl Fn(f64) -> f64, slope_x: impl Fn(f64) -> f64) -> f64 {
    const EPSILON: f64 = 1e-6;
    const NEWTON_STEPS: usize = 8;
    const BISECTION_STEPS: usize = 20;

    let mut u = target;
    for _ in 0..NEWTON_STEPS {
        let err = sample_x(u) - target;
        if err.abs() <= EPSILON {
            return u.clamp(0.0, 1.0);
        }
        let dx = slope_x(u);
        if dx.abs() <= EPSILON {
            break;
        }
        let next = u - err / dx;
        if !(0.0..=1.0).contains(&next) {
            break;
        }
        u = next;
    }

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut mid = target.clamp(lo, hi);
    for _ in 0..BISECTION_STEPS {
        let x = sample_x(mid);
        if (x - target).abs() <= EPSILON {
            return mid;
        }
        if x < target {
            lo = mid;
        } else {
            hi = mid;
        }
        mid = f64::midpoint(lo, hi);
    }
    mid
}

fn sample_steps(count: u32, position: StepPosition, t: f32) -> f32 {
    if count == 0 {
        return 1.0;
    }
    let steps = f64::from(count);
    let scaled = f64::from(t) * steps;
    let stepped = match position {
        StepPosition::Start => scaled.ceil() / steps,
        StepPosition::End => scaled.floor() / steps,
        StepPosition::JumpNone => {
            if count <= 1 {
                0.0
            } else {
                scaled.floor() / f64::from(count - 1)
            }
        }
        StepPosition::JumpBoth => (scaled.floor() + 1.0) / f64::from(count + 1),
    };
    #[expect(clippy::cast_possible_truncation, reason = "stepped progress is clamped to 0.0..=1.0")]
    let value = stepped.clamp(0.0, 1.0) as f32;
    value
}
