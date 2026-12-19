//! The glow over a pane an agent drives, drawn by Core Animation above the whole pane, its bar and page alike. A layer
//! takes no clicks, so the bar and the page under it still do, and its motion runs in the render server, not the app.

use super::Frame;
use crate::Rect;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGMutablePath, CGPath};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSString, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CAGradientLayer, CAKeyframeAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer, CATransaction, kCAAnimationDiscrete,
    kCAFillRuleEvenOdd, kCAGradientLayerRadial,
};
use std::cell::Cell;
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

const PITCH: f64 = 14.;
const BLOBS_PER_EDGE: usize = 4;
const SPARKS: usize = 12;
/// Places each spark hops between, one per twinkle.
const HOPS: usize = 6;

pub(super) struct Halo {
    root: Option<Retained<CALayer>>,
    /// The size its layers were laid out for, whether they move, and their colour; `None` while it's out.
    built: Cell<Option<(f64, f64, bool, u32)>>,
}

impl Halo {
    pub(super) fn new(frame: &Frame) -> Self {
        // SAFETY: on the main thread, where the frame was just added to GPUI's view, which hosts a layer.
        let host: Option<Retained<CALayer>> = unsafe { frame.0.superview() }.and_then(|view| unsafe { msg_send![&*view, layer] });
        let root = host.map(|host| {
            let root = CALayer::new();
            root.setHidden(true);
            root.setGeometryFlipped(true);
            root.setMasksToBounds(true);
            root.setCornerRadius(f64::from(crate::PAGE_RADIUS));
            // Above the pages' views, whose layers AppKit adds beside it.
            root.setZPosition(1000.);
            host.addSublayer(&root);
            root
        });
        Self { root, built: Cell::new(None) }
    }

    /// Lights the glow over `rect`, in the window's points from its top left.
    pub(super) fn show(&self, rect: Rect, moving: bool, rgb: u32) {
        let Some(root) = &self.root else { return };
        let Some(host) = root.superlayer() else { return };
        let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.width), f64::from(rect.height));
        let y = if host.isGeometryFlipped() { y } else { host.bounds().size.height - y - h };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        root.setFrame(CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)));
        if self.built.get() != Some((w, h, moving, rgb)) {
            self.built.set(Some((w, h, moving, rgb)));
            build(root, w, h, moving, host.contentsScale(), rgb);
        }
        if root.isHidden() {
            root.setHidden(false);
            let fade = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
            // SAFETY: opacity animates between numbers.
            unsafe {
                fade.setFromValue(Some(&NSNumber::new_f64(0.)));
                fade.setToValue(Some(&NSNumber::new_f64(1.)));
            }
            fade.setDuration(0.4);
            fade.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(0.23, 1., 0.32, 1.)));
            root.addAnimation_forKey(&fade, Some(&NSString::from_str("fade")));
        }
        CATransaction::commit();
    }

    pub(super) fn hide(&self) {
        let Some(root) = &self.root else { return };
        if self.built.take().is_none() {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        root.setHidden(true);
        // SAFETY: no sublayers is a valid value.
        unsafe { root.setSublayers(None) };
        CATransaction::commit();
    }
}

impl Drop for Halo {
    fn drop(&mut self) {
        if let Some(root) = &self.root {
            root.removeFromSuperlayer();
        }
    }
}

fn build(root: &CALayer, w: f64, h: f64, moving: bool, scale: f64, rgb: u32) {
    let tint = [rgb >> 16, rgb >> 8 & 0xff, rgb & 0xff].map(|c| f64::from(c) / 255.);
    // Lighter, so the sparks read on a dark page too.
    let light = tint.map(|c| c + (1. - c) * 0.3);
    // SAFETY: no sublayers is a valid value.
    unsafe { root.setSublayers(None) };
    let radius = f64::from(crate::PAGE_RADIUS).min(w / 2.).min(h / 2.);
    if radius <= 0. {
        return;
    }
    let bounds = CGRect::new(CGPoint::new(0., 0.), CGSize::new(w, h));
    let mut rng = Rng::new();
    if moving {
        let flow = CALayer::new();
        flow.setFrame(bounds);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for lane in 0..BLOBS_PER_EDGE {
                flow.addSublayer(&blob(&mut rng, w, h, edge, lane, tint));
            }
        }
        root.addSublayer(&flow);
        for _ in 0..SPARKS {
            root.addSublayer(&spark(&mut rng, w, h, scale, light));
        }
        root.addSublayer(&band(bounds, radius, 7., 0.6, scale, tint));
    } else {
        root.addSublayer(&band(bounds, radius, 9., 0.8, scale, tint));
        root.addSublayer(&band(bounds, radius, 40., 0.45, scale, tint));
    }
    let rim = CAShapeLayer::new();
    rim.setFrame(bounds);
    rim.setContentsScale(scale);
    rim.setPath(Some(&rounded(inset(bounds, 0.75), radius - 0.75)));
    rim.setFillColor(None);
    rim.setStrokeColor(Some(&color(tint, 0.9)));
    rim.setLineWidth(1.5);
    root.addSublayer(&rim);
}

/// Light falling inward from the pane's edge: the shadow of everything outside it.
fn band(bounds: CGRect, radius: f64, blur: f64, opacity: f32, scale: f64, tint: [f64; 3]) -> Retained<CALayer> {
    let layer = CAShapeLayer::new();
    layer.setFrame(bounds);
    let path = CGMutablePath::new();
    let outside = CGRect::new(CGPoint::new(-200., -200.), CGSize::new(bounds.size.width + 400., bounds.size.height + 400.));
    // SAFETY: a null transform is allowed.
    unsafe {
        CGMutablePath::add_rect(Some(&path), ptr::null(), outside);
        CGMutablePath::add_rounded_rect(Some(&path), ptr::null(), bounds, radius, radius);
    }
    layer.setPath(Some(&path));
    // SAFETY: a constant Core Animation exports.
    layer.setFillRule(unsafe { kCAFillRuleEvenOdd });
    layer.setFillColor(Some(&color(tint, 1.)));
    layer.setShadowColor(Some(&color(tint, 1.)));
    layer.setShadowOpacity(opacity);
    layer.setShadowRadius(blur);
    layer.setShadowOffset(CGSize::new(0., 0.));
    // The shadow is drawn once, not on every frame the blobs under it move.
    layer.setShouldRasterize(true);
    layer.setRasterizationScale(scale);
    layer.into_super()
}

#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// A soft light drifting along one edge, half outside the pane. Each keeps to its own lane of the edge, overlapping
/// its neighbours', so the light spreads evenly rather than pooling.
fn blob(rng: &mut Rng, w: f64, h: f64, edge: Edge, lane: usize, tint: [f64; 3]) -> Retained<CALayer> {
    let along = matches!(edge, Edge::Top | Edge::Bottom);
    let span = if along { w } else { h };
    let share = 1. / BLOBS_PER_EDGE as f64;
    let len = span * share * rng.range(1.6, 2.);
    let deep = w.min(h) * rng.range(0.07, 0.1);
    let layer = CAGradientLayer::new();
    // SAFETY: a constant Core Animation exports.
    layer.setType(unsafe { kCAGradientLayerRadial });
    let colors = [color(tint, 0.4), color(tint, 0.18), color(tint, 0.)];
    let colors: Vec<&AnyObject> = colors.iter().map(|c| object(c)).collect();
    // SAFETY: a gradient's colours are CGColors.
    unsafe { layer.setColors(Some(&NSArray::from_slice(&colors))) };
    layer.setLocations(Some(&numbers(&[0., 0.4, 1.])));
    layer.setStartPoint(CGPoint::new(0.5, 0.5));
    layer.setEndPoint(CGPoint::new(1., 1.));
    let size = if along { CGSize::new(len, deep * 2.) } else { CGSize::new(deep * 2., len) };
    layer.setBounds(CGRect::new(CGPoint::new(0., 0.), size));
    let at = |rng: &mut Rng| {
        let c = (lane as f64 + 0.5 + rng.range(-0.5, 0.5)) * share * span;
        let point = match edge {
            Edge::Top => NSPoint::new(c, 0.),
            Edge::Bottom => NSPoint::new(c, h),
            Edge::Left => NSPoint::new(0., c),
            Edge::Right => NSPoint::new(w, c),
        };
        (point, rng.range(0.8, 1.05))
    };
    let mut stops: Vec<(NSPoint, f64)> = (0..7).map(|_| at(rng)).collect();
    stops.push(stops[0]);
    let spans: Vec<f64> = (1..stops.len()).map(|_| rng.range(2.6, 5.2)).collect();
    let total: f64 = spans.iter().sum();
    let mut times = vec![0.];
    for span in &spans {
        times.push(times.last().copied().unwrap_or(0.) + span / total);
    }
    layer.setPosition(CGPoint::new(stops[0].0.x, stops[0].0.y));
    let sine = CAMediaTimingFunction::functionWithControlPoints(0.37, 0., 0.63, 1.);
    let curves = NSArray::from_retained_slice(&vec![sine; spans.len()]);
    // SAFETY: any point boxes.
    let points: Vec<Retained<NSValue>> = stops.iter().map(|(p, _)| unsafe { NSValue::valueWithPoint(*p) }).collect();
    let stretch: Vec<f64> = stops.iter().map(|(_, k)| *k).collect();
    for (path, values) in [
        ("position", objects(&points)),
        (if along { "transform.scale.y" } else { "transform.scale.x" }, objects(&stretch.iter().map(|k| NSNumber::new_f64(*k)).collect::<Vec<_>>())),
    ] {
        let anim = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str(path)));
        // SAFETY: points for a position, numbers for a scale.
        unsafe { anim.setValues(Some(&values)) };
        anim.setKeyTimes(Some(&numbers(&times)));
        anim.setTimingFunctions(Some(&curves));
        anim.setDuration(total);
        anim.setRepeatCount(f32::INFINITY);
        layer.addAnimation_forKey(&anim, Some(&NSString::from_str(path)));
    }
    layer.into_super()
}

/// A cluster of dots on the grid that fades in and out, somewhere new each time, mostly near an edge.
fn spark(rng: &mut Rng, w: f64, h: f64, scale: f64, tint: [f64; 3]) -> Retained<CALayer> {
    let n = rng.range(4., 9.).floor() as usize;
    let size = n as f64 * PITCH;
    let layer = CALayer::new();
    layer.setBounds(CGRect::new(CGPoint::new(0., 0.), CGSize::new(size, size)));
    layer.setOpacity(0.);
    let (dim, bright) = (CGMutablePath::new(), CGMutablePath::new());
    for i in 0..n {
        for j in 0..n {
            let d = ((i as f64 - (n - 1) as f64 / 2.).hypot(j as f64 - (n - 1) as f64 / 2.)) / (n as f64 / 2.);
            if d > 1. || rng.next() > 0.5 * (1.2 - d) {
                continue;
            }
            let dot = CGRect::new(CGPoint::new(i as f64 * PITCH + PITCH / 2. - 1.25, j as f64 * PITCH + PITCH / 2. - 1.25), CGSize::new(2.5, 2.5));
            let path = if rng.next() < 0.5 { &dim } else { &bright };
            // SAFETY: a null transform is allowed.
            unsafe { CGMutablePath::add_ellipse_in_rect(Some(path), ptr::null(), dot) };
        }
    }
    for (path, alpha) in [(&dim, 0.55), (&bright, 1.)] {
        let dots = CAShapeLayer::new();
        dots.setFrame(layer.bounds());
        dots.setContentsScale(scale);
        dots.setPath(Some(path));
        dots.setFillColor(Some(&color(tint, alpha)));
        layer.addSublayer(&dots);
    }
    let places: Vec<Retained<NSValue>> = (0..HOPS)
        .map(|_| {
            let (mut x, mut y) = (rng.range(0., (w - size).max(0.)), rng.range(0., (h - size).max(0.)));
            if rng.next() < 0.7 {
                let band = w.min(h) * 0.22;
                match (rng.next() * 4.) as u8 {
                    0 => y = rng.range(0., band),
                    1 => y = rng.range(h - band - size, h - size),
                    2 => x = rng.range(0., band),
                    _ => x = rng.range(w - band - size, w - size),
                }
            }
            let snap = |v: f64| (v / PITCH).round() * PITCH + size / 2.;
            // SAFETY: any point boxes.
            unsafe { NSValue::valueWithPoint(NSPoint::new(snap(x), snap(y))) }
        })
        .collect();
    let (life, rest) = (rng.range(1.4, 2.6), rng.range(0.4, 1.4));
    let period = life + rest;
    let fade = life / period;
    // One offset for both, so each hop lands while the spark is out.
    let offset = rng.range(0., period * HOPS as f64);
    let twinkle = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    // SAFETY: opacity animates between numbers.
    unsafe { twinkle.setValues(Some(&objects(&[0., 1., 0., 0.].map(NSNumber::new_f64)))) };
    twinkle.setKeyTimes(Some(&numbers(&[0., fade * 0.35, fade, 1.])));
    twinkle.setDuration(period);
    let hop = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("position")));
    // SAFETY: positions are points.
    unsafe { hop.setValues(Some(&objects(&places))) };
    hop.setKeyTimes(Some(&numbers(&(0..=HOPS).map(|i| i as f64 / HOPS as f64).collect::<Vec<_>>())));
    // SAFETY: a constant Core Animation exports.
    hop.setCalculationMode(unsafe { kCAAnimationDiscrete });
    hop.setDuration(period * HOPS as f64);
    for (key, anim) in [("twinkle", &twinkle), ("hop", &hop)] {
        anim.setRepeatCount(f32::INFINITY);
        anim.setTimeOffset(offset);
        layer.addAnimation_forKey(anim, Some(&NSString::from_str(key)));
    }
    layer
}

fn color([r, g, b]: [f64; 3], a: f64) -> CFRetained<CGColor> {
    CGColor::new_srgb(r, g, b, a)
}

/// CGColor is toll-free bridged, so it goes in an NSArray as it is.
fn object(color: &CGColor) -> &AnyObject {
    // SAFETY: every CF object is an Objective-C object.
    unsafe { &*(color as *const CGColor).cast::<AnyObject>() }
}

fn numbers(values: &[f64]) -> Retained<NSArray<NSNumber>> {
    NSArray::from_retained_slice(&values.iter().map(|v| NSNumber::new_f64(*v)).collect::<Vec<_>>())
}

fn objects<T: AsRef<AnyObject>>(items: &[Retained<T>]) -> Retained<NSArray> {
    NSArray::from_slice(&items.iter().map(|i| (**i).as_ref()).collect::<Vec<&AnyObject>>())
}

fn rounded(rect: CGRect, radius: f64) -> CFRetained<CGPath> {
    // SAFETY: a null transform is allowed.
    unsafe { CGPath::with_rounded_rect(rect, radius, radius, ptr::null()) }
}

fn inset(rect: CGRect, by: f64) -> CGRect {
    CGRect::new(CGPoint::new(rect.origin.x + by, rect.origin.y + by), CGSize::new(rect.size.width - by * 2., rect.size.height - by * 2.))
}

/// Enough randomness for where lights fall; nothing depends on it.
struct Rng(u64);

impl Rng {
    fn new() -> Self {
        Self(SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1)
    }

    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.next() * (b - a)
    }
}
