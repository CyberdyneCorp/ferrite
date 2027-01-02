//! Runs the program as a user would.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const GOOD: &str = "module top(input clk, input [0:3] d, output reg [0:3] q);
    always @(posedge clk) q <= ~d; endmodule";

/// An empty directory for one test.
fn directory(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn command(directory: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ferrite"));
    command.current_dir(directory).arg("synth").args(arguments);
    command
}

fn synth(directory: &Path, arguments: &[&str]) -> Output {
    command(directory, arguments).output().unwrap()
}

fn tiny() -> String {
    format!("{}/../../tests/liberty/tiny.lib", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn writes_a_netlist_and_statistics() {
    let directory = directory("json");
    fs::write(directory.join("top.v"), GOOD).unwrap();
    let arguments = ["top.v", "--lut", "4", "-o", "top.json", "--stats", "stats.json"];
    let output = synth(&directory, &arguments);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let read = |name| -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(directory.join(name)).unwrap()).unwrap()
    };
    let netlist = read("top.json");
    let port = &netlist["modules"]["top"]["ports"]["d"];
    assert_eq!(port["upto"], 1);
    assert_eq!(port["bits"].as_array().unwrap().len(), 4);
    let stats = read("stats.json");
    assert_eq!(stats["cells"]["flip-flop"], 4);
    assert!(stats["milliseconds"]["map"].is_number());
    let first = fs::read(directory.join("top.json")).unwrap();
    synth(&directory, &arguments);
    assert_eq!(first, fs::read(directory.join("top.json")).unwrap(), "runs differ");
}

#[test]
fn writes_library_cells_as_verilog() {
    let directory = directory("verilog");
    fs::write(directory.join("top.v"), GOOD).unwrap();
    let output = synth(&directory, &["top.v", "--liberty", &tiny(), "-o", "out.v"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let text = fs::read_to_string(directory.join("out.v")).unwrap();
    assert!(text.contains("input [0:3] d;"), "{text}");
    assert!(text.contains("DFF "), "{text}");
}

#[test]
fn errors_leave_the_output_alone() {
    let directory = directory("errors");
    fs::write(directory.join("bad.v"), "module top(output q);\nassign q = nothing;\nendmodule")
        .unwrap();
    fs::write(directory.join("out.json"), "before").unwrap();
    let output = synth(&directory, &["bad.v", "--lut", "4", "-o", "out.json"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("bad.v:2:12: error"));
    assert_eq!(fs::read_to_string(directory.join("out.json")).unwrap(), "before");
}

#[test]
fn a_library_without_a_suitable_flip_flop_is_an_error() {
    let directory = directory("library");
    fs::write(directory.join("top.v"), GOOD).unwrap();
    let output = synth(&directory, &["top.v", "--liberty", &tiny(), "--dont-use", "DFF*"]);
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(message.contains("q[") && message.contains("flip-flop"), "{message}");
}

/// The device and the number of threads may only change the time.
#[test]
fn netlists_do_not_depend_on_the_device() {
    let directory = directory("devices");
    let design = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/designs/operators.v");
    let run = |name: &str, options: &[&str]| {
        let mut arguments = vec![design, "--lut", "4", "-o", "out.json", "--stats", "stats.json"];
        arguments.extend(options);
        let output = synth(&directory, &arguments);
        let message = String::from_utf8_lossy(&output.stderr).into_owned();
        // Most test machines have no GPU, which is the only reason that counts.
        let missing = message.contains("no GPU") || message.contains("no support for GPUs");
        assert!(output.status.success() || missing, "{name}: {message}");
        assert!(!message.contains("the GPU is not used"), "a small design tried to open a device");
        output.status.success().then(|| fs::read(directory.join("out.json")).unwrap())
    };
    let expected = run("one thread", &["--threads", "1"]);
    assert!(expected.is_some());
    assert_eq!(run("seven threads", &["--threads", "7"]), expected);
    assert_eq!(run("auto", &["--gpu", "auto"]), expected);
    let stats = fs::read_to_string(directory.join("stats.json")).unwrap();
    assert!(stats.contains("\"simulator\": \"CPU\""), "a small design opened a device");
    if let Some(found) = run("GPU", &["--gpu", "on"]) {
        assert_eq!(Some(found), expected);
    }
}

/// `--gpu on` must not continue quietly without a device.
#[test]
fn a_missing_device_is_an_error() {
    let directory = directory("missing");
    fs::write(directory.join("top.v"), GOOD).unwrap();
    for (options, part) in [(&[][..], "GPU"), (&["--no-sweep"], "--no-sweep")] {
        let arguments =
            [&["top.v", "--lut", "4", "-o", "out.json", "--gpu", "on"], options].concat();
        let mut command = command(&directory, &arguments);
        // Hides all Vulkan drivers.
        let hide = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"].map(|name| (name, "/nonexistent"));
        let output = command.envs(hide).output().unwrap();
        // Other systems have devices without Vulkan.
        if cfg!(all(feature = "gpu", not(target_os = "linux"))) && options.is_empty() {
            continue;
        }
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && message.contains(part), "{message}");
        assert!(!directory.join("out.json").exists());
    }
}

#[test]
fn reads_vhdl_alone_and_together_with_verilog() {
    let directory = directory("vhdl");
    let source = "entity top is port (Clk, D : in bit; Q : out bit); end;\n\
                  architecture rtl of top is begin Q <= not D; end;";
    fs::write(directory.join("top.vhd"), source).unwrap();
    let around = "module around(input c, input [1:0] d, output [1:0] q);\n\
                  top one(c, d[0], q[0]), two(.clk(c), .d(d[1]), .q(q[1]));\nendmodule\n";
    fs::write(directory.join("around.v"), around).unwrap();
    let output = synth(&directory, &["top.vhd", "--lut", "4", "-o", "top.json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(fs::read_to_string(directory.join("top.json")).unwrap().contains("\"Clk\""));
    let output = synth(&directory, &["top.vhd", "around.v", "--lut", "4", "-o", "both.json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(fs::read_to_string(directory.join("both.json")).unwrap().contains("\"around\""));
}
