use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, Cx, El, Env, Runtime, ScrollSpec, col, el, text};

fn pixels<S: 'static>(gpu: &Gpu, rt: &mut Runtime<S>, size: (u32, u32)) -> Vec<u8> {
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, size);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, [0.0; 4]);
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    target.read(&gpu.device)
}

fn alpha(px: &[u8], width: u32, x: u32, y: u32) -> u8 {
    px[((y * width + x) * 4 + 3) as usize]
}

#[derive(Default)]
struct S {
    pressed: bool,
    stick: bool,
    soft: bool,
}

/// A 100×100 viewport at y 40 whose 140 pt of content overflows it by 40 pt.
fn view(s: &S, _: &mut Cx<S>) -> El {
    let mut scroll = col().key("scroll").size(100.0, 100.0).scroll(ScrollSpec { stick_bottom: s.stick })
        .child(el().size(100.0, 60.0).fill(Color::WHITE))
        .child(el().key("under").size(100.0, 80.0).fill(Color::WHITE).on_press(|s: &mut S| s.pressed = true));
    if s.soft {
        scroll = scroll.clip_fade(0.0, 0.0, 0.0, 16.0);
    }
    col().size(100.0, 200.0).child(el().h(40.0)).child(scroll)
}

#[test]
fn overflowing_scroll_content_stays_inside_the_box_as_it_scrolls() {
    let Some(gpu) = Gpu::test_headless() else { return };
    let size = (100, 200);
    let mut rt = Runtime::new(S::default(), view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 130), 255, "inside the box");
    assert_eq!(alpha(&px, 100, 50, 160), 0, "overflow below the box isn't drawn");
    assert!(rt.instances.iter().all(|i| i.fade[3] == 0), "clip-radius lane stays reserved");

    // Scrolled to the end, the content moves under a clip that stays put.
    rt.wheel(50.0, 90.0, -40.0);
    rt.frame(1.0 / 120.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 45), 255, "top of the box");
    assert_eq!(alpha(&px, 100, 50, 135), 255, "bottom of the box");
    assert_eq!(alpha(&px, 100, 50, 20), 0, "content scrolled above the box isn't drawn");

    // Opened at the bottom, the top of the content is clipped too.
    let mut rt = Runtime::new(S { stick: true, ..S::default() }, view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, size);
    assert_eq!(alpha(&px, 100, 50, 45), 255);
    assert_eq!(alpha(&px, 100, 50, 20), 0, "stick_bottom content above the box isn't drawn");
}

#[test]
fn a_press_outside_the_box_misses_clipped_content() {
    let mut rt = Runtime::new(S::default(), view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.pointer_down(50.0, 160.0);
    rt.pointer_up(50.0, 160.0);
    rt.frame(1.0 / 120.0);
    assert!(!rt.state.pressed, "the overflowing part of the child isn't hit");
    rt.pointer_down(50.0, 130.0);
    rt.pointer_up(50.0, 130.0);
    rt.frame(1.0 / 120.0);
    assert!(rt.state.pressed, "the visible part still is");
}

#[test]
fn an_explicit_soft_clip_still_wins() {
    let Some(gpu) = Gpu::test_headless() else { return };
    let mut rt = Runtime::new(S { soft: true, ..S::default() }, view, (100.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let px = pixels(&gpu, &mut rt, (100, 200));
    let edge = alpha(&px, 100, 50, 136);
    assert!(edge > 0 && edge < 128, "16 pt fade at the bottom edge: {edge}");
    assert_eq!(alpha(&px, 100, 50, 160), 0);
    assert!(rt.instances.iter().all(|i| i.fade[3] == 0));
}

#[test]
fn packed_fades_survive_group_layer_projection_without_double_application() {
    fn layered(state: &(f32, bool), _: &mut Cx<(f32, bool)>) -> El {
        let mut group = col().size(80.0, 64.0).opacity(state.0)
            .child(el().size(80.0, 32.0).fill(Color::WHITE))
            .child(el().size(80.0, 32.0).fill(Color::WHITE));
        if state.1 { group = group.clip_rounded(16.0); }
        el().size(128.0, 128.0).child(col().absolute(16.0, 16.0).size(80.0, 80.0)
            .clip_fade(0.0, 16.0, 0.0, 0.0)
            // Intersect before isolation: the composite must decode a nonzero origin offset.
            .child(col().absolute(0.0, 8.0).size(80.0, 64.0).clip_soft(0.0).child(group)))
    }
    let Some(gpu) = Gpu::test_headless() else { return };
    for (scale, rounded) in [(1.0, false), (2.0, false), (1.0, true), (2.0, true)] {
        let size = ((128.0 * scale) as u32, (128.0 * scale) as u32);
        let env = Env::new(true, scale);
        let mut plain = Runtime::new((1.0, rounded), layered, (128.0, 128.0), env);
        let mut isolated = Runtime::new((0.5, rounded), layered, (128.0, 128.0), env);
        plain.frame(0.0); isolated.frame(0.0);
        assert!(isolated.instances.iter().any(|i| i.params[1] == rune::render::KIND_LAYER));
        assert!(isolated.instances.iter().any(|i| i.fade[2] != 0), "exercise inherited origin offsets");
        assert_eq!(isolated.instances.iter().any(|i| i.fade[3] != 0), rounded);
        let a = pixels(&gpu, &mut plain, size);
        let b = pixels(&gpu, &mut isolated, size);
        assert!(a.as_chunks::<4>().0.iter().any(|p| p[3] > 0 && p[3] < 255));
        for (direct, group) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
            let expected = (f32::from(direct[3]) * 0.5).round() as u8;
            assert!(group[3].abs_diff(expected) <= 1, "layer changed fade coverage: {direct:?} / {group:?}");
        }
    }
}

#[test]
fn narrower_nested_edge_and_streaming_mask_survive_outer_fades() {
    use rune::render::unpack_fade;
    let Some(gpu) = Gpu::test_headless() else { return };
    for scale in [1.0, 2.0] {
        fn nested(outer: &bool, _: &mut Cx<bool>) -> El {
            col().size(80.0, 200.0).clip_fade(0.0, if *outer { 24.0 } else { 0.0 }, 0.0, 0.0)
                .child(el().h(40.0))
                .child(col().size(80.0, 80.0).clip_fade(0.0, 8.0, 0.0, 0.0)
                    .child(el().size(80.0, 80.0).fill(Color::WHITE)))
        }
        let size = ((80.0 * scale) as u32, (200.0 * scale) as u32);
        let env = Env::new(true, scale);
        let mut plain = Runtime::new(false, nested, (80.0, 200.0), env);
        let mut outer = Runtime::new(true, nested, (80.0, 200.0), env);
        plain.frame(0.0); outer.frame(0.0);
        let a = pixels(&gpu, &mut plain, size);
        let b = pixels(&gpu, &mut outer, size);
        assert_eq!(a, b, "8px inner edge remains inside the finished 24px ancestor ramp");
        assert!(b[(((40.0 * scale) as u32 * size.0 + 20) * 4 + 3) as usize] < 30);

        fn streaming(s: &(bool, f32), _: &mut Cx<(bool, f32)>) -> El {
            col().size(80.0, 200.0).clip_fade(0.0, 0.0, 0.0, if s.0 { 24.0 } else { 0.0 })
                .child(col().w_full().growth(rune::el::GrowthSpec { edge: rune::growth::edge::FAST_FEATHER, ..Default::default() })
                    .child(col().key("row").w_full().streaming(true)
                        .child(el().size(80.0, s.1).fill(Color::WHITE))))
        }
        let render = |faded| {
            let mut rt = Runtime::new((faded, 20.0), streaming, (80.0, 200.0), env);
            rt.frame(0.0);
            rt.update(|s, _| s.1 = 80.0);
            rt.frame(1.0 / 60.0);
            let instance = rt.instances.iter().find(|i| i.fill[3] == 1.0).unwrap();
            let (width, offset) = unpack_fade(instance.fade);
            assert!(width[3] > 0.0 && width[3] < 24.0 * scale);
            assert_eq!(offset[3], 0.0, "row_mask belongs to the growing row's bottom");
            pixels(&gpu, &mut rt, size)
        };
        assert_eq!(render(false), render(true), "streaming row mask survives a transcript's larger bottom fade");
    }
}

fn faded_rows(faded: &bool, _: &mut Cx<bool>) -> El {
    let row = || col().size(120.0, 20.0).clip_fade(0.0, 0.0, 8.0, 0.0)
        .child(text("MMMMMMMMMMMMMM").color(Color::WHITE));
    col().size(120.0, 100.0).clip_fade(0.0, if *faded { 16.0 } else { 0.0 }, 0.0, if *faded { 16.0 } else { 0.0 })
        .child(row()).child(el().h(20.0)).child(row()).child(el().h(20.0)).child(row())
}

#[test]
fn nested_row_text_keeps_full_alpha_in_the_middle_of_a_faded_list() {
    let Some(gpu) = Gpu::test_headless() else { return };
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    for scale in [1.0, 2.0] {
        let (w, h) = ((120.0 * scale) as u32, (100.0 * scale) as u32);
        let target = Offscreen::new(&gpu.device, w, h);
        let mut render = |faded, old_bug| {
            let mut rt = Runtime::new(faded, faded_rows, (120.0, 100.0), Env::new(true, scale));
            rt.frame(0.0);
            if old_bug {
                for instance in &mut rt.instances { instance.fade[2] = 0; }
            }
            renderer.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (w, h));
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut encoder, &target.view, [0.0; 4]);
            target.copy(&mut encoder);
            gpu.queue.submit([encoder.finish()]);
            target.read(&gpu.device)
        };
        let plain = render(false, false);
        let faded = render(true, false);
        let broken = render(true, true);
        let middle = ((40.0 * scale) as usize * w as usize * 4)..((60.0 * scale) as usize * w as usize * 4);
        assert_eq!(plain[middle.clone()], faded[middle.clone()], "the row's own right fade must not restart top/bottom fades");
        let alpha = |pixels: &[u8]| pixels.as_chunks::<4>().0.iter().map(|p| u64::from(p[3])).sum::<u64>();
        assert!(alpha(&faded[middle.clone()]) > 0);
        assert!(alpha(&broken[middle.clone()]) < alpha(&faded[middle]) / 2, "fixture must catch the old washout");
        let top = 0..(20.0 * scale) as usize * w as usize * 4;
        assert!(alpha(&faded[top.clone()]) < alpha(&plain[top]), "the ancestor fade still acts at the list edge");
    }
}

#[test]
fn a_linear_fade_falls_in_proportion_to_distance_from_the_edge() {
    fn faded(linear: &bool, _: &mut Cx<bool>) -> El {
        let content = el().size(100.0, 100.0).fill(Color::WHITE);
        let clip = col().size(100.0, 100.0);
        if *linear { clip.clip_fade_linear(0.0, 0.0, 0.0, 40.0) } else { clip.clip_fade(0.0, 0.0, 0.0, 40.0) }.child(content)
    }
    let Some(gpu) = Gpu::test_headless() else { return };
    let mut linear = Runtime::new(true, faded, (100.0, 100.0), Env::new(true, 1.0));
    let mut smooth = Runtime::new(false, faded, (100.0, 100.0), Env::new(true, 1.0));
    linear.frame(0.0); smooth.frame(0.0);
    let bottom = |rt: &Runtime<bool>| rt.instances.iter().map(|i| rune::render::unpack_fade(i.fade).0[3]).find(|&w| w != 0.0);
    assert_eq!((bottom(&linear), bottom(&smooth)), (Some(-40.0), Some(40.0)), "a linear width packs negative");
    let (lin, eased) = (pixels(&gpu, &mut linear, (100, 100)), pixels(&gpu, &mut smooth, (100, 100)));
    // Row `y` has its centre 99.5 - y in from the bottom edge.
    for (y, x) in [(89, 0.2625), (79, 0.5125), (69, 0.7625)] {
        let a = alpha(&lin, 100, 50, y);
        assert!((f32::from(a) - x * 255.0).abs() <= 2.0, "row {y}: {a}, want {}", x * 255.0);
    }
    assert!(alpha(&eased, 100, 50, 89) < alpha(&lin, 100, 50, 89) - 20, "smoothstep stays lower near the edge");
    assert_eq!(alpha(&lin, 100, 50, 50), 255, "whole above the ramp");
}

#[test]
fn scaled_world_hits_sibling_overlap_unless_unscaled_parent_viewport_clips() {
    #[derive(Clone, Copy)]
    enum ClipAt { None, ScaledWorld, ParentViewport }
    #[derive(Clone, Copy)]
    enum ScaleVia { Live, Static }
    struct State {
        clip: ClipAt,
        via: ScaleVia,
        zoom: rune::Live<f32>,
        hit: Option<&'static str>,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let panel = el().key("panel").size(100.0, 200.0)
            .on_press(|s: &mut State| s.hit = Some("panel"));
        let item = el().key("item").size(200.0, 200.0)
            .on_press(|s: &mut State| s.hit = Some("world"));
        let mut world = el().key("world").size(200.0, 200.0).child(item);
        world = match s.via {
            ScaleVia::Live => world.live_scale(&s.zoom),
            ScaleVia::Static => world.scale(2.0),
        };
        if matches!(s.clip, ClipAt::ScaledWorld) {
            world = world.clip_soft(0.0);
        }
        let mut viewport = el().key("viewport").size(200.0, 200.0).child(world);
        if matches!(s.clip, ClipAt::ParentViewport) {
            viewport = viewport.clip_soft(0.0);
        }
        rune::row().size(400.0, 200.0).child(panel).child(viewport)
    }
    let click = |clip, via, x, y| {
        let mut rt = Runtime::new(
            State { clip, via, zoom: rune::Live::new(2.0), hit: None },
            view,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 120.0);
        rt.state.hit
    };
    for via in [ScaleVia::Live, ScaleVia::Static] {
        // At 2x scale about its centre (200, 100), the 200x200 world spans x = [0, 400],
        // covering the earlier left sibling panel at x = [0, 100].
        assert_eq!(click(ClipAt::None, via, 50.0, 100.0), Some("world"),
            "unclipped scaled world intercepts presses over an earlier sibling");
        assert_eq!(click(ClipAt::ScaledWorld, via, 50.0, 100.0), Some("world"),
            "a clip on the scaled world itself scales with its drawn rect and still covers the sibling");
        assert_eq!(click(ClipAt::ParentViewport, via, 50.0, 100.0), Some("panel"),
            "an unscaled .clip_soft(0.0) parent viewport keeps presses on the earlier sibling");
        assert_eq!(click(ClipAt::ParentViewport, via, 150.0, 100.0), Some("world"),
            "presses inside the clipped parent viewport still reach the scaled world");
    }
}

#[test]
fn inner_digit_wheel_fade_does_not_clobber_growing_row_feather() {
    use rune::render::{KIND_GLYPH, KIND_LAYER, KIND_LAYER_END, unpack_fade};
    let Some(gpu) = Gpu::test_headless() else { return };
    #[derive(Clone, Copy)]
    struct S {
        mounted: bool,
        wheel_fade: bool,
    }
    fn view(s: &S, _: &mut Cx<S>) -> El {
        let font = rune::TextStyle::new(14.0, 500.0);
        let mut digit = el().key("wheel").h(20.0).child(text("1").key("digit").font(font).color(Color::WHITE));
        if s.wheel_fade {
            digit = digit.clip_fade_linear(0.0, 1.5, 0.0, 1.5);
        }
        let cmd = rune::row()
            .key("cmd")
            .w_full()
            .h(30.0)
            .pt(5.0)
            .gap(4.0)
            .fold_glide(rune::Spring::new(0.26, 0.0))
            .fold_feather(10.0)
            .child(text("Ran").font(font).color(Color::WHITE))
            .child(digit)
            .child(text("command").font(font).color(Color::WHITE));
        let stack = col()
            .key("rows")
            .w_full()
            .growth(rune::el::GrowthSpec::default())
            .virtualize(30.0)
            .child(el().key("head").w_full().h(200.0))
            .children(s.mounted.then_some(cmd))
            .child(el().key("status").w_full().h(24.0));
        col().size(200.0, 160.0).scroll(ScrollSpec { stick_bottom: true }).child(stack)
    }
    for scale in [1.0, 2.0] {
        let size = ((200.0 * scale) as u32, (160.0 * scale) as u32);
        let env = Env::new(true, scale);
        let mut wheeled = Runtime::new(S { mounted: false, wheel_fade: true }, view, (200.0, 160.0), env);
        let mut plain = Runtime::new(S { mounted: false, wheel_fade: false }, view, (200.0, 160.0), env);
        wheeled.frame(0.0);
        plain.frame(0.0);
        for rt in [&mut wheeled, &mut plain] {
            rt.update(|s, tx| {
                s.mounted = true;
                tx.grow_visible_tail("rows");
            });
        }
        let mut checked_overlap = false;
        for _ in 0..24 {
            wheeled.frame(1.0 / 120.0);
            plain.frame(1.0 / 120.0);
            let cmd_id = wheeled.elements().into_iter().find(|e| e.key.as_deref() == Some("cmd")).map(|e| e.rect[3]).unwrap_or(0.0);
            // Once the row's bottom passes the 25 pt wheel bottom (5 pt top pad + 20 pt wheel)
            // while its 10 pt growth feather still covers the digit (`25.0 < h < 27.0`),
            // the 1.5 pt wheel fade must not overwrite the row's smoothstep growth feather.
            if (25.1..27.0).contains(&cmd_id) {
                checked_overlap = true;
                let mut layer_bottoms = Vec::new();
                for inst in &wheeled.instances {
                    if inst.params[1] == KIND_LAYER {
                        layer_bottoms.push(unpack_fade(inst.fade).0[3]);
                    } else if inst.params[1] == KIND_LAYER_END {
                        layer_bottoms.pop();
                    } else if inst.params[1] == KIND_GLYPH {
                        let own_b = unpack_fade(inst.fade).0[3];
                        let outer_smooth = layer_bottoms.iter().copied().fold(own_b, f32::max);
                        assert!(
                            outer_smooth > 3.0 * scale,
                            "scale {scale} h {cmd_id}: glyph bottom fade must keep outer smoothstep growth feather, got own={own_b} layers={layer_bottoms:?}"
                        );
                    }
                }
                let a = pixels(&gpu, &mut wheeled, size);
                let b = pixels(&gpu, &mut plain, size);
                let diff = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y) as u32).max().unwrap_or(0);
                assert!(diff <= 2, "scale {scale} h {cmd_id}: inner 1.5 pt wheel fade popped digit alpha (max channel diff {diff})");
            }
        }
        assert!(checked_overlap, "scale {scale}: row growth should cross the inner wheel bottom while feathered");
        for _ in 0..60 {
            wheeled.frame(1.0 / 120.0);
        }
        // At rest (`row_mask` off), the digit's own 1.5 pt linear wheel fade takes over cleanly.
        let settled_linear = wheeled
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_GLYPH)
            .map(|i| unpack_fade(i.fade).0[3])
            .any(|w| (w + 1.5 * scale).abs() < 0.25);
        assert!(settled_linear, "scale {scale}: settled digit keeps its own -1.5 pt linear wheel fade");
    }
}

/// `clip_alpha_stops` (`CLIP_WGSL`) evaluated on the GPU for a table of inputs, one compute
/// invocation each: the shader's own numbers, not 8-bit pixels. Each case clips to
/// `[0, 0, 100, 100]` with only its named edges faded. Also checks the first ramp when drawn.
#[test]
fn clip_alpha_stops_pins_stop_ramps_offsets_and_corners() {
    use rune::wgpu;
    use rune::wgpu::util::DeviceExt;
    let Some(gpu) = Gpu::test_headless() else { return };
    const SHADER: &str = "
struct Case { p: vec2<f32>, stops: vec2<f32>, c: vec4<f32>, packed: vec4<u32> };
@group(0) @binding(0) var<storage, read> cases: array<Case>;
@group(0) @binding(1) var<storage, read_write> alphas: array<f32>;
@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = cases[id.x];
    alphas[id.x] = clip_alpha_stops(k.p, k.c, k.packed, k.stops);
}
";
    // Edge widths `[left, top, right, bottom]` as f16 pairs, and one offset byte per edge: its low
    // 7 bits are the ramp's origin in 127ths of the width, bit 7 picks the explicit stops.
    let packed = |width: [f32; 4], offset: [u32; 4], radius: f32| {
        let h = |w: f32| u32::from(half::f16::from_f32(w).to_bits());
        [h(width[0]) | h(width[1]) << 16, h(width[2]) | h(width[3]) << 16,
         offset[0] | offset[1] << 8 | offset[2] << 16 | offset[3] << 24, radius.to_bits()]
    };
    // `ScrollFade::stops` `(0.25, 0.16), (0.5, 0.5), (0.75, 0.84)`, packed in 200ths as
    // `ScrollFade::packed_stops` packs them for `Globals::flags[2..4]`.
    let q = |v: f32| (v * 200.0).round() as u32;
    let stops = [(q(0.25) | q(0.16) << 8 | q(0.5) << 16) as f32, (q(0.5) | q(0.75) << 8 | q(0.84) << 16) as f32];
    let left = |w: f32, off: u32| packed([w, 0.0, 0.0, 0.0], [off, 0, 0, 0], 0.0);
    let half_way = 64.0 / 127.0;
    let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
    let cases: &[(&str, [f32; 2], [u32; 4], f32)] = &[
        ("stops, first segment", [2.5, 50.0], left(20.0, 0x80), 0.08),
        ("stops, second segment", [7.5, 50.0], left(20.0, 0x80), 0.33),
        ("stops, third segment", [12.5, 50.0], left(20.0, 0x80), 0.67),
        ("stops, last segment", [17.5, 50.0], left(20.0, 0x80), 0.92),
        ("stops, past the width", [25.0, 50.0], left(20.0, 0x80), 1.0),
        ("stops, outside the edge", [-1.0, 50.0], left(20.0, 0x80), 0.0),
        ("stops, origin half way in", [2.5, 50.0], left(20.0, 0x80 | 64),
            0.5 + 0.34 * ((2.5 + half_way * 20.0) / 20.0 - 0.5) / 0.25),
        ("stops, origin on the hard edge", [0.25, 50.0], left(20.0, 0x80 | 127), 0.75),
        ("stops on left and top", [7.5, 12.5], packed([20.0, 20.0, 0.0, 0.0], [0x80, 0x80, 0, 0], 0.0), 0.33 * 0.67),
        ("stops left, smoothstep right", [87.5, 50.0], packed([100.0, 0.0, 16.0, 0.0], [0x80, 0, 0, 0], 0.0),
            0.92 * smooth(12.5 / 16.0)),
        ("smoothstep, origin half way in", [2.5, 50.0], left(20.0, 64), smooth((2.5 + half_way * 20.0) / 20.0)),
        ("plain smoothstep", [5.0, 50.0], left(20.0, 0), 0.15625),
        ("plain linear", [5.0, 50.0], left(-20.0, 0), 0.25),
        ("rounded corner", [3.0, 3.0], packed([0.0; 4], [0; 4], 10.0), 0.5 + 10.0 - 7.0 * std::f32::consts::SQRT_2),
    ];
    let mut words: Vec<u32> = Vec::new();
    for (_, p, fade, _) in cases {
        words.extend([p[0], p[1], stops[0], stops[1], 0.0, 0.0, 100.0, 100.0].map(f32::to_bits));
        words.extend(fade);
    }
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(format!("{}\n{SHADER}", rune::render::CLIP_WGSL).into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None,
    });
    let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None, contents: bytemuck::cast_slice(&words), usage: wgpu::BufferUsages::STORAGE,
    });
    let size = (cases.len() * 4) as u64;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: output.as_entire_binding() },
        ],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(cases.len() as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
    gpu.queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map the alphas"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU finishes the dispatch");
    let mapped = readback.slice(..).get_mapped_range().expect("read the alphas");
    let alphas: Vec<f32> = mapped.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    for ((name, p, _, want), got) in cases.iter().zip(alphas) {
        assert!((got - *want).abs() <= 1e-5, "{name} at {p:?}: alpha {got}, want {want}");
    }

    // The fragment shader must also interpolate between stops. Sample fully inside the white
    // quad, where rasterizer edge coverage cannot account for a difference in alpha.
    let size = (100, 100);
    let mut rt = Runtime::new((), |_, _| el().size(100.0, 100.0).fill(Color::WHITE),
        (100.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let instance = rt.instances.iter_mut().find(|i| i.fill[3] == 1.0).expect("white quad");
    instance.clip = [0.0, 0.0, 100.0, 100.0];
    instance.fade = left(20.0, 0x80);
    let mut renderer = Renderer::new(device, OFFSCREEN_FORMAT);
    renderer.set_fade_stops(stops);
    let target = Offscreen::new(device, size.0, size.1);
    renderer.prepare(device, &gpu.queue, &mut rt.text.atlas, &rt.instances, size);
    let mut encoder = device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, [0.0; 4]);
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    let px = target.read(device);
    // At each midpoint: alpha 0.08, 0.33, 0.67 and 0.92, rounded to the nearest byte.
    for (x, want) in [(2, 20), (7, 84), (12, 171), (17, 235)] {
        let got = alpha(&px, size.0, x, 50);
        assert!(got.abs_diff(want) <= 1, "stop ramp at pixel ({x}, 50): alpha {got}, want {want}");
    }
}
