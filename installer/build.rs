// Embeds the icon. The app itself is attached to the finished setup program
// by `cargo xtask dist-windows` (see `payload()` in src/main.rs).

fn main() {
    bpos_winres::embed(
        std::path::Path::new("../assets/icon/icon.ico"),
        &[("ProductName", "BermudaPOS Setup"), ("FileDescription", "BermudaPOS Setup"), ("LegalCopyright", "MIT License")],
    );
}
