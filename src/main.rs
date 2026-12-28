fn main() {
    token_trigger::runner::install_interrupt_handler();
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(token_trigger::cli::run(args));
}
