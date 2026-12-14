//! Resource limits for presets.
//!
//! Presets are shared and downloaded, so the loader treats them as
//! untrusted: a typo such as `vertices = 100000000` must give a clear error
//! at load time, not stall the compositor's GPU queue or exhaust video
//! memory. The limits are generous (every built-in preset uses a small
//! fraction of each) and documented in `docs/dev/presets.md`. The renderer
//! enforces the runtime side (instance counts from parameters, buffer memory
//! at the real output size) with the same constants.

use super::{BufferFormat, ParamKind, Preset};

/// Maximum number of `[[pass]]` entries.
pub const MAX_PASSES: usize = 32;
/// Maximum `repeat` of one pass.
pub const MAX_REPEAT: u32 = 64;
/// Maximum number of pass executions per frame (every pass's `repeat`, summed).
pub const MAX_PASS_RUNS: u32 = 128;
/// Maximum number of `[[buffer]]` entries.
pub const MAX_BUFFERS: usize = 16;
/// Maximum `vertices` of a geometry pass (per instance).
pub const MAX_VERTICES: u32 = 1 << 22;
/// Maximum instance count, fixed or from an `int` parameter (parameter
/// values are clamped to it at run time).
pub const MAX_INSTANCES: u32 = 1 << 20;
/// Maximum vertex shader invocations of one draw (`vertices × instances`).
/// Instance counts from parameters are clamped to respect it at run time.
pub const MAX_DRAW_VERTICES: u64 = 1 << 24;
/// Maximum vertex shader invocations per frame (every geometry pass's
/// `vertices × instances × repeat`, summed), counted at the parameters'
/// declared maximum.
pub const MAX_FRAME_VERTICES: u64 = 1 << 26;
/// Output size buffer memory is budgeted at (4K UHD, `render_scale` 1).
pub const NOMINAL_OUTPUT: (u32, u32) = (3840, 2160);
/// Maximum memory of all buffers at [`NOMINAL_OUTPUT`], ping-pong pairs
/// counted twice.
pub const MAX_BUFFER_BYTES: u64 = 512 << 20;
/// Maximum size of one shader file.
pub const MAX_FILE_BYTES: u64 = 1 << 20;

/// Bytes per texel of a buffer format.
pub fn texel_bytes(format: BufferFormat) -> u64 {
    match format {
        BufferFormat::Rgba8 => 4,
        BufferFormat::Rgba16f => 8,
        BufferFormat::Rgba32f => 16,
    }
}

/// Memory of `preset`'s buffers for an output of `output` pixels: the same
/// sizing rule as the renderer (`scale` relative to the output, or a fixed
/// `size`), with buffers that a pass reads while writing counted twice
/// (ping-pong pairs).
pub fn buffer_bytes(preset: &Preset, output: (u32, u32)) -> u64 {
    let m = &preset.manifest;
    m.buffers
        .iter()
        .map(|b| {
            let (w, h) = match b.size {
                Some([w, h]) => (u64::from(w), u64::from(h)),
                None => (
                    ((f64::from(output.0) * f64::from(b.scale)).round() as u64).max(1),
                    ((f64::from(output.1) * f64::from(b.scale)).round() as u64).max(1),
                ),
            };
            let ping_pong = m
                .passes
                .iter()
                .any(|p| p.target.as_deref() == Some(b.id.as_str()) && p.inputs.contains(&b.id));
            w * h * texel_bytes(b.format) * if ping_pong { 2 } else { 1 }
        })
        .sum()
}

/// Check every limit; `Err` carries a message for `PresetError::Invalid`.
/// Runs after the structural checks (ids, references) have passed.
pub(super) fn check(preset: &Preset) -> Result<(), String> {
    let m = &preset.manifest;
    for (name, source) in &preset.files {
        if source.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "{name}: {} KiB is over the {} KiB file limit",
                source.len() >> 10,
                MAX_FILE_BYTES >> 10
            ));
        }
    }
    if m.passes.len() > MAX_PASSES {
        return Err(format!("{} passes (max {MAX_PASSES})", m.passes.len()));
    }
    if m.buffers.len() > MAX_BUFFERS {
        return Err(format!("{} buffers (max {MAX_BUFFERS})", m.buffers.len()));
    }
    let mut runs = 0u32;
    let mut frame_vertices = 0u64;
    for (i, pass) in m.passes.iter().enumerate() {
        let label = pass.name.clone().unwrap_or_else(|| format!("pass {i}"));
        if !(1..=MAX_REPEAT).contains(&pass.repeat) {
            return Err(format!("{label}: repeat must be 1..={MAX_REPEAT}"));
        }
        runs += pass.repeat;
        let vertices = pass.vertices.unwrap_or(3);
        if vertices > MAX_VERTICES {
            return Err(format!("{label}: vertices = {vertices} (max {MAX_VERTICES})"));
        }
        let instances = match (&pass.instances_param, pass.instances) {
            (Some(p), _) => {
                // Unbounded int parameters are clamped at run time; budget
                // the frame with the clamped worst case.
                let max = preset
                    .param(p)
                    .filter(|s| s.kind == ParamKind::Int)
                    .and_then(|s| s.max)
                    .map_or(f64::from(MAX_INSTANCES), f64::from);
                let fit = (MAX_DRAW_VERTICES / u64::from(vertices.max(1))) as f64;
                max.clamp(0.0, f64::from(MAX_INSTANCES)).min(fit) as u64
            }
            (None, n) => {
                let n = n.unwrap_or(1);
                if n > MAX_INSTANCES {
                    return Err(format!("{label}: instances = {n} (max {MAX_INSTANCES})"));
                }
                let draw = u64::from(vertices) * u64::from(n);
                if draw > MAX_DRAW_VERTICES {
                    return Err(format!(
                        "{label}: vertices × instances = {draw} (max {MAX_DRAW_VERTICES} per draw)"
                    ));
                }
                u64::from(n)
            }
        };
        frame_vertices += u64::from(vertices) * instances * u64::from(pass.repeat);
    }
    if runs > MAX_PASS_RUNS {
        return Err(format!("{runs} pass runs per frame, counting `repeat` (max {MAX_PASS_RUNS})"));
    }
    if frame_vertices > MAX_FRAME_VERTICES {
        return Err(format!(
            "{frame_vertices} vertex shader runs per frame at the parameters' maximum (max {MAX_FRAME_VERTICES})"
        ));
    }
    let bytes = buffer_bytes(preset, NOMINAL_OUTPUT);
    if bytes > MAX_BUFFER_BYTES {
        let (w, h) = NOMINAL_OUTPUT;
        return Err(format!(
            "buffers need {} MiB at {w}x{h} (max {} MiB; use a smaller `scale`/`size` or format)",
            bytes >> 20,
            MAX_BUFFER_BYTES >> 20
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::preset::{PresetError, PresetOrigin};

    fn load(extra: &str) -> Result<Preset, PresetError> {
        let manifest = format!(
            "id = \"lim\"\nname = \"L\"\ndescription = \"d\"\n\
             [[param]]\nid = \"count\"\nlabel = \"C\"\nkind = \"int\"\ndefault = 10\nmin = 0\nmax = 100000\n\
             {extra}\n[[pass]]\nfragment = \"main.frag\"\n"
        );
        let files = BTreeMap::from([
            ("main.frag".to_owned(), "void main() {}".to_owned()),
            ("geo.vert".to_owned(), "void main() {}".to_owned()),
        ]);
        Preset::from_parts("lim", &manifest, files, PresetOrigin::Builtin)
    }

    fn err(extra: &str) -> String {
        load(extra).unwrap_err().to_string()
    }

    #[test]
    fn generous_presets_load() {
        load("[[buffer]]\nid = \"a\"\nscale = 1.0\nformat = \"rgba16f\"\npersistent = true\n\
              [[pass]]\nfragment = \"main.frag\"\ntarget = \"a\"\ninputs = [\"a\"]\nrepeat = 32\n\
              [[pass]]\nvertex = \"geo.vert\"\nfragment = \"main.frag\"\ntarget = \"a\"\nvertices = 6\ninstances_param = \"count\"")
        .unwrap();
    }

    #[test]
    fn geometry_limits() {
        let geo = "[[pass]]\nvertex = \"geo.vert\"\nfragment = \"main.frag\"\n";
        assert!(err(&format!("{geo}vertices = 100000000")).contains("vertices = 100000000"));
        assert!(err(&format!("{geo}vertices = 4096\ninstances = 1000000")).contains("per draw"));
        assert!(err(&format!("{geo}instances = 2000000")).contains("max 1048576"));
        // 4M vertices at the parameter's maximum, 20 times a frame.
        let e = err(&format!("{geo}vertices = 4000000\ninstances_param = \"count\"\nrepeat = 20"));
        assert!(e.contains("vertex shader runs per frame"), "{e}");
    }

    #[test]
    fn pass_and_buffer_counts() {
        let pass = "[[pass]]\nfragment = \"main.frag\"\n";
        assert!(err(&pass.repeat(40)).contains("passes (max 32)"));
        assert!(err(&format!("{pass}repeat = 0")).contains("repeat must be 1..=64"));
        assert!(err(&format!("{pass}repeat = 65")).contains("repeat must be 1..=64"));
        let e = err(&format!("{pass}repeat = 64\n{pass}repeat = 64"));
        assert!(e.contains("pass runs per frame"), "{e}");
        let buffers: String =
            (0..17).map(|i| format!("[[buffer]]\nid = \"b{i}\"\nsize = [4, 4]\n")).collect();
        assert!(err(&buffers).contains("17 buffers"));
    }

    #[test]
    fn buffer_memory_at_4k() {
        // 7680x4320 rgba32f, ping-pong: about 1 GiB.
        let e = err("[[buffer]]\nid = \"big\"\nscale = 2.0\nformat = \"rgba32f\"\n\
                     [[pass]]\nfragment = \"main.frag\"\ntarget = \"big\"\ninputs = [\"big\"]");
        assert!(e.contains("MiB at 3840x2160"), "{e}");
        let p = load(
            "[[buffer]]\nid = \"grid\"\nsize = [384, 216]\nformat = \"rgba32f\"\n\
                      [[pass]]\nfragment = \"main.frag\"\ntarget = \"grid\"\ninputs = [\"grid\"]",
        )
        .unwrap();
        assert_eq!(buffer_bytes(&p, (1, 1)), 384 * 216 * 16 * 2);
    }

    #[test]
    fn huge_files_are_rejected() {
        let manifest =
            "id = \"lim\"\nname = \"L\"\ndescription = \"d\"\n[[pass]]\nfragment = \"main.frag\"\n";
        let big = format!("void main() {{}}\n{}", "//\n".repeat(400_000));
        let files = BTreeMap::from([("main.frag".to_owned(), big)]);
        let e = Preset::from_parts("lim", manifest, files, PresetOrigin::Builtin).unwrap_err().to_string();
        assert!(e.contains("file limit"), "{e}");
    }

    #[cfg(feature = "builtin-presets")]
    #[test]
    fn builtins_use_a_fraction_of_the_limits() {
        let lib = crate::preset::PresetLibrary::builtin();
        assert!(lib.errors().is_empty(), "{:?}", lib.errors());
        for p in lib.iter() {
            assert!(buffer_bytes(p, NOMINAL_OUTPUT) <= MAX_BUFFER_BYTES / 2, "{}", p.id());
        }
    }
}
