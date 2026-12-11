//! Writes PNG previews of the built-in receipt templates: cargo run --example render_preview -- out_dir
use kasir::model::*;
use kasir::receipt::*;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out).unwrap();
    let mut s = Settings::default();
    s.store.name = "Kopi Senja".into();
    for t in Template::ALL {
        for paper in [PaperWidth::Mm58, PaperWidth::Mm80] {
            s.receipt.design = ReceiptDesign::template(*t, paper);
            let sale = sample_sale(&s);
            let r = render(&s.receipt.design, &sale, &s, &out, Mode::Print);
            let name = format!("{}-{}.png", t.label().to_lowercase(), paper.label().replace(' ', ""));
            std::fs::write(out.join(name), r.to_png()).unwrap();
        }
    }
}
