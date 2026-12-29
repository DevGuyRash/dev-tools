#[path = "../windows_resources.rs"]
mod windows_resources;

mod build_info {
    include!("../build_info_build.rs");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    build_info::main();
    windows_resources::embed()
}
