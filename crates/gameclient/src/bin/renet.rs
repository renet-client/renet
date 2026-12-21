//! `renet`: the ReNet client binary (`main` of `engine/client/client.cpp`)
//! with the ported game client (`renet_gameclient::GameClient`).

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    renet_gameclient::runner::run_client(&args)
}
