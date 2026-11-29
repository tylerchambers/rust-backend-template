#[expect(
    clippy::print_stdout,
    reason = "The exporter writes the requested document to stdout"
)]
fn main() {
    println!("{}", api::openapi());
}
