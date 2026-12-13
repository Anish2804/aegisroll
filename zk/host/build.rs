//! Compiles the SP1 guest programs (zk/guest) to RISC-V ELFs with the `succinct` toolchain.
fn main() {
    sp1_build::build_program_with_args("../guest", Default::default());
}
