use std::time::{Duration, Instant};

use ide_core::testing::scratch;
use objc2_metal::{MTLCreateSystemDefaultDevice, MTLPixelFormat};

use super::*;

const TERMINAL: [&str; 2] = ["quad_vertex", "quad_fragment"];

/// The terminal's shader with one constant of its vertex function changed, so that no cache of Metal's holds its
/// library or pipeline yet.
fn unseen_shader() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    let nonce = 1.0 + f64::from(nanos % 1_000_000) * 1e-9;
    let source = include_str!("terminal.metal");
    let unseen = source.replacen("1.0 - point.y", &format!("{nonce:.9} - point.y"), 1);
    assert_ne!(unseen, source, "the shader still has the constant to change");
    unseen
}

/// The terminal's pipeline as `Gpu::new` describes it, with the functions of `library`.
fn describe(library: &ProtocolObject<dyn MTLLibrary>) -> Retained<MTLRenderPipelineDescriptor> {
    let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name));
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setVertexFunction(function("quad_vertex").as_deref());
    descriptor.setFragmentFunction(function("quad_fragment").as_deref());
    // SAFETY: Every pipeline descriptor has colour attachment 0.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    attachment.setBlendingEnabled(true);
    descriptor
}

fn compiled(device: &ProtocolObject<dyn MTLDevice>, source: &str) -> Library {
    device
        .newLibraryWithSource_options_error(&NSString::from_str(source), None)
        .expect("the shader compiles")
}

/// Whether `archive` alone gives the pipeline of `descriptor`, without compiling it.
fn holds(device: &ProtocolObject<dyn MTLDevice>, archive: &Archive, descriptor: &MTLRenderPipelineDescriptor) -> bool {
    let held = archive.held.lock_ignoring_poison();
    descriptor.setBinaryArchives(Some(&NSArray::from_slice(&[&*held.0])));
    device
        .newRenderPipelineStateWithDescriptor_options_reflection_error(
            descriptor,
            MTLPipelineOption::FailOnBinaryArchiveMiss,
            None,
        )
        .is_ok()
}

#[test]
fn the_next_start_takes_the_library_and_the_pipeline_from_the_archive() {
    let Some(device) = MTLCreateSystemDefaultDevice() else {
        return;
    };
    let dir = scratch("archive");
    let source = unseen_shader();
    let first = Archive::open(&device, &dir, &[&source]).expect("Metal makes an archive");
    assert!(
        first.library(&device, &TERMINAL).is_none(),
        "a new archive has no library"
    );
    let descriptor = describe(&compiled(&device, &source));
    assert!(!holds(&device, &first, &descriptor), "a new archive holds no pipeline");
    first.pipeline(&device, &descriptor).expect("the pipeline compiles");
    assert!(first.path().is_file(), "the archive is written for the next start");
    let next = Archive::open(&device, &dir, &[&source]).expect("the archive opens again");
    let library = next
        .library(&device, &TERMINAL)
        .expect("the next start has the library");
    assert!(
        next.library(&device, &["object_vertex"]).is_none(),
        "the archive lacks the functions it never had"
    );
    let descriptor = describe(&library);
    assert!(
        holds(&device, &next, &descriptor),
        "the next start loads the pipeline from the archive"
    );
    next.pipeline(&device, &descriptor).expect("the pipeline loads");
}

#[test]
fn the_library_of_an_archive_holds_the_functions_of_every_shader_kept_in_it() {
    let Some(device) = MTLCreateSystemDefaultDevice() else {
        return;
    };
    let dir = scratch("archive-two");
    let source = unseen_shader();
    let archive = Archive::open(&device, &dir, &[&source, crate::pipelines::SHADER]).expect("an archive");
    archive
        .pipeline(&device, &describe(&compiled(&device, &source)))
        .expect("the terminal's pipeline");
    crate::pipelines::objects(&device, Some(&archive)).expect("the objects' pipeline");
    let next = Archive::open(&device, &dir, &[&source, crate::pipelines::SHADER]).expect("the archive opens again");
    assert!(next.library(&device, &TERMINAL).is_some());
    assert!(next.library(&device, &["object_vertex", "object_fragment"]).is_some());
    crate::pipelines::objects(&device, Some(&next)).expect("the objects' pipeline from the archive");
}

#[test]
fn other_shaders_begin_a_new_archive_and_the_old_one_goes() {
    let Some(device) = MTLCreateSystemDefaultDevice() else {
        return;
    };
    let dir = scratch("archive-change");
    let old_source = unseen_shader();
    let old = Archive::open(&device, &dir, &[&old_source]).expect("Metal makes an archive");
    old.pipeline(&device, &describe(&compiled(&device, &old_source)))
        .expect("the pipeline compiles");
    let new_source = format!("{old_source}\n// changed\n");
    let new = Archive::open(&device, &dir, &[&new_source]).expect("Metal makes an archive");
    assert_ne!(new.path(), old.path());
    assert!(
        new.library(&device, &TERMINAL).is_none(),
        "the library of other shaders is not taken"
    );
    new.pipeline(&device, &describe(&compiled(&device, &new_source)))
        .expect("the pipeline compiles");
    assert!(new.path().is_file());
    assert!(!old.path().exists(), "the archive of the old shaders is removed");
}

/// The variable that makes `budget_child` one start of `budget_a_cold_metal_cache_takes_the_shaders_from_the_archive`.
const CHILD: &str = "TERM_ARCHIVE_BUDGET_CHILD";

/// One start in a process of its own, as `budget_a_cold_metal_cache_takes_the_shaders_from_the_archive` runs it:
/// prints how long the library and the pipeline took, from the archive or without it.
#[test]
#[ignore = "one start of the timing budget below, which runs it in a process of its own"]
fn budget_child() {
    let Ok(role) = std::env::var(CHILD) else { return };
    let dir = PathBuf::from(std::env::var("TERM_ARCHIVE_BUDGET_DIR").expect("the folder"));
    let source = std::fs::read_to_string(dir.join("shader.metal")).expect("the shader");
    let device = MTLCreateSystemDefaultDevice().expect("a GPU");
    let archive = Archive::open(&device, &dir, &[&source]).expect("Metal makes an archive");
    let started = Instant::now();
    let library = match role.as_str() {
        "archive" => archive
            .library(&device, &TERMINAL)
            .expect("the archive has the library"),
        _ => compiled(&device, &source),
    };
    let library_took = started.elapsed();
    let descriptor = describe(&library);
    let started = Instant::now();
    match role.as_str() {
        "archive" => assert!(holds(&device, &archive, &descriptor), "the archive holds the pipeline"),
        _ => drop(
            device
                .newRenderPipelineStateWithDescriptor_error(&descriptor)
                .expect("the pipeline compiles"),
        ),
    }
    let pipeline_took = started.elapsed();
    if role == "cold" {
        archive.pipeline(&device, &descriptor).expect("the pipeline is kept");
    }
    println!(
        "budget {role} library {:.3} pipeline {:.3}",
        library_took.as_secs_f64() * 1000.0,
        pipeline_took.as_secs_f64() * 1000.0
    );
}

/// Runs `budget_child` as `role` in a new process and returns its library and pipeline times in milliseconds.
fn start(role: &str, dir: &Path) -> (f64, f64) {
    let output = std::process::Command::new(std::env::current_exe().expect("the test program"))
        .args([
            "--exact",
            "archive::tests::budget_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, role)
        .env("TERM_ARCHIVE_BUDGET_DIR", dir)
        .output()
        .expect("the test program runs");
    let out = String::from_utf8_lossy(&output.stdout);
    let line = out
        .lines()
        .find_map(|line| Some(line.split_once(&format!("budget {role} library "))?.1))
        .unwrap_or_else(|| {
            panic!(
                "no times from {role}: {out} {}",
                String::from_utf8_lossy(&output.stderr)
            )
        });
    let (library, pipeline) = line.split_once(" pipeline ").expect("both times");
    (
        library.parse().expect("a time"),
        pipeline.trim().parse().expect("a time"),
    )
}

#[test]
#[ignore = "a timing budget (O68), run by make perf on an idle Mac"]
fn budget_a_cold_metal_cache_takes_the_shaders_from_the_archive() {
    if MTLCreateSystemDefaultDevice().is_none() {
        return;
    }
    let dir = scratch("archive-budget");
    std::fs::write(dir.join("shader.metal"), unseen_shader()).expect("the shader is written");
    let cold = start("cold", &dir);
    let (mut cached, mut archived) = (Vec::new(), Vec::new());
    for _ in 0..10 {
        cached.push(start("metal-cache", &dir));
        archived.push(start("archive", &dir));
    }
    let total = |(library, pipeline): (f64, f64)| library + pipeline;
    let durations = |samples: &[(f64, f64)]| {
        samples
            .iter()
            .map(|sample| Duration::from_secs_f64(total(*sample) / 1000.0))
            .collect::<Vec<_>>()
    };
    ide_core::perf::durations(
        "ide-ui-terminal-render: shaders from the archive",
        &durations(&archived),
    );
    ide_core::perf::durations(
        "ide-ui-terminal-render: shaders from Metal's cache",
        &durations(&cached),
    );
    ide_core::perf::durations("ide-ui-terminal-render: shaders compiled cold", &durations(&[cold]));
    let median = |samples: &mut Vec<(f64, f64)>| {
        samples.sort_by(|a, b| total(*a).total_cmp(&total(*b)));
        samples[samples.len() / 2]
    };
    let (cached, archived) = (median(&mut cached), median(&mut archived));
    eprintln!(
        "library + pipeline in ms, medians: cold {:.2} + {:.2}, Metal's cache {:.2} + {:.2}, archive {:.2} + {:.2}",
        cold.0, cold.1, cached.0, cached.1, archived.0, archived.1
    );
    assert!(
        total(archived) < total(cold),
        "the archive {archived:?} against compiling {cold:?}"
    );
}
