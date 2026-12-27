fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(token_trigger::cli::run(args));
}
