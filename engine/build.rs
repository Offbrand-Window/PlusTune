fn main() {
    println!("cargo:rerun-if-changed=cpp/simulation.cpp");
    println!("cargo:rerun-if-changed=cpp/sim.h");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("cpp/simulation.cpp")
        .warnings(true)
        .compile("plus_sim");
}
