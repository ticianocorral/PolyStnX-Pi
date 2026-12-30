fn main() {
    println!("cargo:rerun-if-changed=src/log_shim.c");
    cc::Build::new().file("src/log_shim.c").warnings(false).compile("polystnx_log_shim");
}
