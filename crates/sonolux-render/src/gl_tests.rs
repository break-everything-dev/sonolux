//! Unit tests that need a real GL context (headless EGL). They are skipped,
//! with a note on stderr, when no EGL display is available.

use std::collections::BTreeMap;
use std::sync::Arc;

use glow::HasContext;
use sonolux_core::preset::{Preset, PresetLibrary, PresetOrigin};

use crate::gl_util::{compile_shader, link_program};
use crate::ubo::{FrameUniforms, FRAME_FIELDS};
use crate::{OfflineRenderer, RenderError, RenderSettings, Transition};

fn offline(library: PresetLibrary) -> Option<OfflineRenderer> {
    match OfflineRenderer::new(
        32,
        32,
        Arc::new(library),
        RenderSettings { seed: Some(1), ..Default::default() },
    ) {
        Ok(r) => Some(r),
        Err(RenderError::Egl(e)) => {
            eprintln!("skipping GL test: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn frame_block_offsets_match_gl() {
    let Some(off) = offline(PresetLibrary::empty()) else { return };
    let gl = off.gl().clone();
    let fs = format!(
        "#version 330 core\n{}out vec4 fragColor;\nvoid main() {{ fragColor = vec4(uResolution, uAspect, uTime); }}\n",
        crate::shader::FRAME_BLOCK
    );
    let vs = compile_shader(&gl, glow::VERTEX_SHADER, crate::shader::FULLSCREEN_VERTEX).unwrap();
    let fs = compile_shader(&gl, glow::FRAGMENT_SHADER, &fs).unwrap();
    let program = link_program(&gl, vs, fs).unwrap();
    // SAFETY: test-only GL calls on the current context.
    unsafe {
        let block = gl.get_uniform_block_index(program, "SonoluxFrame").expect("block is active");
        let size = gl.get_active_uniform_block_parameter_i32(program, block, glow::UNIFORM_BLOCK_DATA_SIZE);
        assert_eq!(size as usize, std::mem::size_of::<FrameUniforms>());
        let names: Vec<&str> = FRAME_FIELDS.iter().map(|f| f.0).collect();
        let indices: Vec<u32> = gl
            .get_uniform_indices(program, &names)
            .into_iter()
            .zip(&names)
            .map(|(i, n)| i.unwrap_or_else(|| panic!("{n} is not an active uniform")))
            .collect();
        let offsets = gl.get_active_uniforms_parameter(program, &indices, glow::UNIFORM_OFFSET);
        for ((name, expected), got) in FRAME_FIELDS.iter().zip(offsets) {
            assert_eq!(got as usize, *expected, "offset of {name}");
        }
        gl.delete_program(program);
    }
}

const MANIFEST: &str = r#"
    id = "broken"
    name = "Broken"
    description = "Shader errors"
    [[pass]]
    name = "main"
    fragment = "main.frag"
"#;

fn broken(main: &str, util: &str) -> Preset {
    let files = BTreeMap::from([
        ("main.frag".to_owned(), main.to_owned()),
        ("util.glsl".to_owned(), util.to_owned()),
    ]);
    Preset::from_parts("broken", MANIFEST, files, PresetOrigin::Builtin).unwrap()
}

#[test]
fn compile_errors_name_preset_pass_file_and_line() {
    let mut lib = PresetLibrary::empty();
    lib.insert(broken("// line 1\nvoid main() {\n    fragColor = vec4(oops);\n}\n", ""));
    let Some(mut off) = offline(lib) else { return };
    let err = off.renderer().set_preset("broken", Transition::Cut).unwrap_err();
    let RenderError::Shader { preset, pass, file, log } = &err else { panic!("{err}") };
    assert_eq!((preset.as_str(), pass.as_str(), file.as_str()), ("broken", "main", "main.frag"));
    assert!(log.contains("main.frag:3"), "{log}");

    // Errors inside an include point at the included file.
    let mut lib = PresetLibrary::empty();
    lib.insert(broken(
        "#include \"util.glsl\"\nvoid main() {\n    fragColor = vec4(helper());\n}\n",
        "float helper() {\n    return nope;\n}\n",
    ));
    let Some(mut off) = offline(lib) else { return };
    let err = off.renderer().set_preset("broken", Transition::Cut).unwrap_err();
    assert!(err.to_string().contains("util.glsl:2"), "{err}");
}
