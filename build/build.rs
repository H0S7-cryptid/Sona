use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/sona.ico");
    println!("cargo:rerun-if-changed=licenses/THIRD-PARTY-NOTICES.txt");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("assets/sona.ico", out.join("sona.ico")).unwrap();
    fs::copy("licenses/THIRD-PARTY-NOTICES.txt", out.join("notices.txt")).unwrap();
    fs::write(
        out.join("sona.rc"),
        "1 ICON \"sona.ico\"\n2 RCDATA \"notices.txt\"\n",
    )
    .unwrap();

    let mut resource;
    let object;
    if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        object = "sona.o";
        resource = Command::new("windres");
        resource.args(["-i", "sona.rc", "-O", "coff", "-o", object]);
    } else {
        object = "sona.res";
        resource = Command::new("rc.exe");
        resource.args(["/nologo", "sona.rc"]);
    }
    assert!(resource.current_dir(&out).status().unwrap().success());
    println!("cargo:rustc-link-arg={}", out.join(object).display());
}
