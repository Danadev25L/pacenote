#[tokio::main]
async fn main() {
    let args = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // Ends at once, also if somebody still waits for the keyboard.
    std::process::exit(pacenote::cli::main(args).await)
}
