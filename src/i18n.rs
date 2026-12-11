//! Two languages: Bahasa Indonesia (default) and English.
//!
//! UI text is written in English in the code and looked up here. `tr()` returns
//! the Indonesian text when the app language is Indonesian.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Id,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Id => "id",
            Lang::En => "en",
        }
    }
    pub fn from_code(c: &str) -> Lang {
        if c.eq_ignore_ascii_case("en") { Lang::En } else { Lang::Id }
    }
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Id => "Bahasa Indonesia",
            Lang::En => "English",
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Id }
}

/// Translate an English UI string.
pub fn tr(en: &str) -> &str {
    if lang() == Lang::En {
        return en;
    }
    indonesian(en).unwrap_or(en)
}

/// Translate a template with `{}` slots, then fill them in order.
pub fn ftr(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let t = tr(template);
    let mut out = String::with_capacity(t.len() + 16);
    let mut parts = t.split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, part) in parts.enumerate() {
        if let Some(a) = args.get(i) {
            out.push_str(&a.to_string());
        }
        out.push_str(part);
    }
    out
}

/// "Jumat, 11 Desember 2026" / "Friday, 11 December 2026"
pub fn long_date(d: chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    if lang() == Lang::En {
        return d.format("%A, %d %B %Y").to_string();
    }
    const DAYS: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
    const MONTHS: [&str; 12] = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember",
    ];
    format!(
        "{}, {} {} {}",
        DAYS[d.weekday().num_days_from_monday() as usize],
        d.day(),
        MONTHS[d.month0() as usize],
        d.year()
    )
}

fn indonesian(en: &str) -> Option<&'static str> {
    Some(match en {
        " · saved {}" => " · hemat {}",
        " · {} off" => " · diskon {}",
        "+ Add order discount" => "+ Tambah diskon pesanan",
        "/dev/usb/lp0 or COM3" => "/dev/usb/lp0 atau COM3",
        "A new version ({}) is available" => "Versi baru ({}) tersedia",
        "Accept cash" => "Terima tunai",
        "Acquirer (gopay or airpay shopee)" => "Acquirer (gopay atau airpay shopee)",
        "Add to receipt" => "Tambah ke struk",
        "Add to sale" => "Tambah ke pesanan",
        "Add your services and items in Items, then start selling. You can replay this tutorial any time from Settings." => "Tambahkan layanan dan item di menu Item, lalu mulai berjualan. Tutorial ini bisa diputar ulang kapan saja dari Pengaturan.",
        "Address" => "Alamat",
        "Adjustment" => "Penyesuaian",
        "Alignment" => "Perataan",
        "All" => "Semua",
        "All stocked up" => "Semua stok aman",
        "All time" => "Semua waktu",
        "Amount" => "Jumlah",
        "Any ESC/POS thermal printer (Epson, Xprinter, EPPOS, Rongta, Zjiang…). Paper size is set in Receipt design." => "Printer thermal ESC/POS apa saja (Epson, Xprinter, EPPOS, Rongta, Zjiang…). Ukuran kertas diatur di Desain struk.",
        "Apply discount" => "Terapkan diskon",
        "Arrange" => "Atur",
        "Ask the customer to scan with any QRIS app" => "Minta pelanggan memindai dengan aplikasi QRIS apa saja",
        "Average sale" => "Rata-rata penjualan",
        "Back" => "Kembali",
        "Barcode" => "Barcode",
        "Barcode content" => "Isi barcode",
        "Bold" => "Tebal",
        "Box" => "Kotak",
        "Cancel" => "Batal",
        "Cash" => "Tunai",
        "Cash  {}" => "Tunai  {}",
        "Cash / QRIS" => "Tunai / QRIS",
        "Cash only" => "Hanya tunai",
        "Cash received" => "Uang diterima",
        "Cash works offline. QRIS needs internet and an account with one of these gateways. Keys stay on this computer." => "Tunai bisa tanpa internet. QRIS butuh internet dan akun di salah satu gateway ini. Kunci disimpan di komputer ini.",
        "Center" => "Tengah",
        "Change" => "Kembalian",
        "Channel ID" => "Channel ID",
        "Charge" => "Bayar",
        "Charge {}" => "Bayar {}",
        "Check for updates automatically" => "Periksa pembaruan otomatis",
        "Check now" => "Periksa sekarang",
        "Choose how customers pay. QRIS needs an account with a payment provider; fill in the fields it gives you." => "Pilih cara pelanggan membayar. QRIS butuh akun di penyedia pembayaran; isi kolom yang mereka berikan.",
        "Choose image…" => "Pilih gambar…",
        "Choose logo…" => "Pilih logo…",
        "Choose top bar logo…" => "Pilih logo bilah atas…",
        "Classic" => "Klasik",
        "Clear" => "Hapus",
        "Client ID" => "Client ID",
        "Client ID (BRN-…)" => "Client ID (BRN-…)",
        "Client ID / Partner ID" => "Client ID / Partner ID",
        "Client secret" => "Client secret",
        "Close" => "Tutup",
        "Complete sale" => "Selesaikan penjualan",
        "Config file" => "File konfigurasi",
        "Copies" => "Salinan",
        "Couldn't check for updates: {}" => "Gagal memeriksa pembaruan: {}",
        "Couldn't save settings: {}" => "Gagal menyimpan pengaturan: {}",
        "Couldn't save the sale: {}" => "Gagal menyimpan penjualan: {}",
        "Couldn't save: {}" => "Gagal menyimpan: {}",
        "Couldn't use that file: {}" => "File itu tidak bisa dipakai: {}",
        "Creating QRIS…" => "Membuat QRIS…",
        "Currency" => "Mata uang",
        "Custom" => "Lainnya",
        "Custom amount" => "Nominal bebas",
        "Custom text" => "Teks bebas",
        "Customers" => "Pelanggan",
        "Cut paper" => "Potong kertas",
        "DOKU SNAP QRIS. Upload the matching public key in the DOKU dashboard." => "DOKU SNAP QRIS. Unggah public key pasangannya di dashboard DOKU.",
        "Dark mode" => "Mode gelap",
        "Dashboard" => "Dasbor",
        "Dashed" => "Putus-putus",
        "Date & time" => "Tanggal & jam",
        "Date format" => "Format tanggal",
        "Decimals" => "Desimal",
        "Default" => "Standar",
        "Delete" => "Hapus",
        "Delete element" => "Hapus elemen",
        "Deleted {}" => "{} dihapus",
        "Description (optional)" => "Keterangan (opsional)",
        "Device / port" => "Perangkat / port",
        "Discount" => "Diskon",
        "Discount %" => "Diskon %",
        "Discount buttons (%)" => "Tombol diskon (%)",
        "Discount on whole order" => "Diskon seluruh pesanan",
        "Discount · {}" => "Diskon · {}",
        "Don't allow selling tracked items that are out of stock" => "Jangan izinkan menjual barang yang stoknya habis",
        "Downloading the update… the app will restart" => "Mengunduh pembaruan… aplikasi akan dimulai ulang",
        "Drag to move · drag the corner to resize · arrows nudge (Shift = 5 mm) · Delete removes · Ctrl/Cmd+Z undo" => "Seret untuk memindah · seret sudut untuk ubah ukuran · tombol panah menggeser (Shift = 5 mm) · Delete menghapus · Ctrl/Cmd+Z batal",
        "Duplicate" => "Duplikat",
        "Edit item" => "Ubah item",
        "Emoji or 1-3 letters" => "Emoji atau 1-3 huruf",
        "Exact" => "Uang pas",
        "Export Excel" => "Ekspor Excel",
        "Export everything (items, settings, receipt design, logo and images, payment keys, sales history) into one file. Import it on another PC or to restore a backup." => "Ekspor semuanya (item, pengaturan, desain struk, logo dan gambar, kunci pembayaran, riwayat penjualan) ke satu file. Impor di PC lain atau untuk memulihkan cadangan.",
        "Export everything…" => "Ekspor semuanya…",
        "Export failed: {}" => "Ekspor gagal: {}",
        "Exported everything to {}" => "Semua diekspor ke {}",
        "Exported to {}" => "Diekspor ke {}",
        "Feed lines" => "Baris kosong",
        "Fill in the payment fields, or press Skip" => "Isi kolom pembayaran, atau tekan Lewati",
        "Find printers" => "Cari printer",
        "Footer message" => "Pesan penutup",
        "Full width" => "Lebar penuh",
        "Generate path" => "Path generate",
        "Give the item a name" => "Beri nama item",
        "Height" => "Tinggi",
        "Hide when zero" => "Sembunyikan jika nol",
        "History" => "Riwayat",
        "IP address" => "Alamat IP",
        "ITEM" => "ITEM",
        "Image" => "Gambar",
        "Import (keep my sales)…" => "Impor (simpan penjualan saya)…",
        "Import failed: {}" => "Impor gagal: {}",
        "Import incl. sales…" => "Impor termasuk penjualan…",
        "Imported. Your previous data was backed up in the data folder." => "Berhasil diimpor. Data sebelumnya dicadangkan di folder data.",
        "In stock" => "Stok",
        "Including {} {}" => "Termasuk {} {}",
        "Installed printer" => "Printer terpasang",
        "Inventory" => "Inventaris",
        "Item added" => "Item ditambahkan",
        "Item list" => "Daftar item",
        "Item saved" => "Item disimpan",
        "Items" => "Item",
        "Items & prices" => "Item & harga",
        "Items ({})" => "Item ({})",
        "Items sold" => "Item terjual",
        "LOW AT" => "BATAS",
        "Label" => "Label",
        "Language" => "Bahasa",
        "Last 7 days" => "7 hari terakhir",
        "Later" => "Nanti",
        "Leave empty: cashier types the price" => "Kosongkan: kasir mengetik harganya",
        "Leave tax empty if you don't charge tax." => "Kosongkan pajak jika tidak memungut pajak.",
        "Left" => "Kiri",
        "Let's set up your counter. It takes about a minute, and you can change everything later in Settings." => "Ayo siapkan kasir Anda. Hanya sekitar satu menit, dan semuanya bisa diubah nanti di Pengaturan.",
        "Light mode" => "Mode terang",
        "Line" => "Garis",
        "Live (production)" => "Live (produksi)",
        "Logo" => "Logo",
        "Logo + name" => "Logo + nama",
        "Logo set. Use Logo… to replace it." => "Logo sudah diatur. Pakai Logo… untuk menggantinya.",
        "Logo updated" => "Logo diperbarui",
        "Look" => "Tampilan",
        "Low" => "Menipis",
        "Low stock" => "Stok menipis",
        "Max discount %" => "Diskon maks %",
        "Merchant ID" => "Merchant ID",
        "Midtrans Core API, payment_type qris." => "Midtrans Core API, payment_type qris.",
        "Minimal" => "Minimal",
        "Monospace font" => "Font monospace",
        "Name" => "Nama",
        "Needs restocking" => "Perlu diisi ulang",
        "Network (LAN/Wi-Fi)" => "Jaringan (LAN/Wi-Fi)",
        "Netzme uses the Bank Indonesia SNAP standard. Base URLs and paths come with your Netzme API onboarding." => "Netzme memakai standar SNAP Bank Indonesia. Base URL dan path diberikan saat onboarding API Netzme.",
        "New item" => "Item baru",
        "New price" => "Harga baru",
        "New price {} · was {}" => "Harga baru {} · dari {}",
        "New sale" => "Transaksi baru",
        "Next" => "Lanjut",
        "No QRIS" => "Tanpa QRIS",
        "No QRIS (cash only)" => "Tanpa QRIS (hanya tunai)",
        "No installed printers found" => "Tidak ada printer terpasang",
        "No items yet" => "Belum ada item",
        "No logo yet — the Logo element prints your store name instead." => "Belum ada logo — elemen Logo mencetak nama toko sebagai gantinya.",
        "No payment method is switched on. Turn on cash or QRIS in Settings." => "Tidak ada metode pembayaran yang aktif. Aktifkan tunai atau QRIS di Pengaturan.",
        "No price = the cashier types the amount at checkout (handy for services)." => "Tanpa harga = kasir mengetik nominal saat bayar (cocok untuk jasa).",
        "No printer" => "Tanpa printer",
        "No sales in this period yet" => "Belum ada penjualan di periode ini",
        "No sales yet" => "Belum ada penjualan",
        "None" => "Tidak ada",
        "Not enough" => "Kurang",
        "Not tracked" => "Tidak dilacak",
        "Note" => "Catatan",
        "Note (supplier, reason…)" => "Catatan (pemasok, alasan…)",
        "Nothing" => "Kosong",
        "Number of items" => "Jumlah item",
        "Number style" => "Format angka",
        "Off" => "Mati",
        "Only cash for now" => "Hanya tunai untuk sekarang",
        "Open cash drawer" => "Buka laci kas",
        "Open data folder" => "Buka folder data",
        "Open price" => "Harga bebas",
        "Optional code" => "Kode opsional",
        "Optional. You can design your receipt later in Receipt design." => "Opsional. Desain struk bisa diatur nanti di Desain struk.",
        "Order discount" => "Diskon pesanan",
        "Order {}" => "Pesanan {}",
        "Other" => "Lainnya",
        "Out" => "Habis",
        "Out of stock" => "Stok habis",
        "Paid by customer" => "Dibayar pelanggan",
        "Paid exact amount" => "Dibayar uang pas",
        "Paper" => "Kertas",
        "Payment" => "Pembayaran",
        "Payment & change" => "Pembayaran & kembalian",
        "Payment complete" => "Pembayaran berhasil",
        "Payment method" => "Metode pembayaran",
        "Payment methods" => "Metode pembayaran",
        "Payments" => "Pembayaran",
        "Phone" => "Telepon",
        "Pick an item to edit, or add a new one" => "Pilih item untuk diubah, atau tambah yang baru",
        "Port" => "Port",
        "Position (mm)" => "Posisi (mm)",
        "Postal" => "Kode pos",
        "Postal code" => "Kode pos",
        "Preview with a sale" => "Pratinjau dengan transaksi",
        "Price" => "Harga",
        "Prices include tax" => "Harga sudah termasuk pajak",
        "Print automatically after each sale" => "Cetak otomatis setiap transaksi",
        "Print failed: {}" => "Gagal mencetak: {}",
        "Print receipt" => "Cetak struk",
        "Printer name" => "Nama printer",
        "Printing…" => "Mencetak…",
        "Private key (paste PEM)" => "Private key (tempel PEM)",
        "Production base URL" => "Base URL produksi",
        "QR code" => "Kode QR",
        "QR content" => "Isi QR",
        "QR expires (min)" => "QR kedaluwarsa (menit)",
        "QRIS reference" => "Referensi QRIS",
        "Quantity" => "Jumlah",
        "Query path" => "Path query",
        "Receipt" => "Struk",
        "Receipt design" => "Desain struk",
        "Receipt design saved" => "Desain struk disimpan",
        "Receipt logo…" => "Logo struk…",
        "Receipt no." => "No. struk",
        "Receipt number" => "Nomor struk",
        "Receipt number prefix" => "Awalan nomor struk",
        "Receipt printed" => "Struk dicetak",
        "Receipt printer" => "Printer struk",
        "Receipts grow with the number of items. Empty things (like Change when the customer paid exact) are left out and the rest moves up." => "Struk memanjang sesuai jumlah item. Bagian kosong (seperti Kembalian saat uang pas) dihilangkan dan sisanya naik.",
        "Recent sales" => "Penjualan terbaru",
        "Ref" => "Ref",
        "Remove logo" => "Hapus logo",
        "Replace image…" => "Ganti gambar…",
        "Replace top bar logo…" => "Ganti logo bilah atas…",
        "Replay welcome tutorial" => "Putar ulang tutorial",
        "Reprint" => "Cetak ulang",
        "Restock" => "Isi stok",
        "Revenue" => "Pendapatan",
        "Revenue by day" => "Pendapatan per hari",
        "Revenue by hour" => "Pendapatan per jam",
        "Revert" => "Kembalikan",
        "Right" => "Kanan",
        "STATUS" => "STATUS",
        "STOCK" => "STOK",
        "Sale" => "Penjualan",
        "Sales" => "Penjualan",
        "Sandbox base URL" => "Base URL sandbox",
        "Sandbox mode — use the gateway's simulator to pay" => "Mode sandbox — pakai simulator gateway untuk membayar",
        "Save" => "Simpan",
        "Save item" => "Simpan item",
        "Save settings" => "Simpan pengaturan",
        "Search items…" => "Cari item…",
        "Secret key" => "Secret key",
        "Select a sale to see its receipt" => "Pilih transaksi untuk melihat struknya",
        "Select an element on the receipt to edit it." => "Pilih elemen di struk untuk mengubahnya.",
        "Select an item to restock or count it" => "Pilih item untuk isi stok atau hitung ulang",
        "Sell" => "Jual",
        "Separator line" => "Garis pemisah",
        "Server key" => "Server key",
        "Services & items" => "Layanan & item",
        "Set counted amount" => "Set hasil hitung",
        "Set in item editor" => "Diatur di editor item",
        "Set price" => "Isi harga",
        "Settings" => "Pengaturan",
        "Settings saved" => "Pengaturan disimpan",
        "Short by {}" => "Kurang {}",
        "Show quantity (2x)" => "Tampilkan jumlah (2x)",
        "Show unit price line" => "Tampilkan harga satuan",
        "Size (pt)" => "Ukuran (pt)",
        "Skip" => "Lewati",
        "Skip tutorial" => "Lewati tutorial",
        "Start selling" => "Mulai berjualan",
        "Still needed: {}" => "Masih perlu diisi: {}",
        "Stock added" => "Stok ditambahkan",
        "Stock count saved" => "Hasil hitung stok disimpan",
        "Stock not tracked yet" => "Stok belum dilacak",
        "Stock value" => "Nilai stok",
        "Store" => "Toko",
        "Store ID" => "Store ID",
        "Store ID (optional)" => "Store ID (opsional)",
        "Store name" => "Nama toko",
        "Store name " => "Nama toko",
        "Subtitle (optional)" => "Subjudul (opsional)",
        "Subtotal" => "Subtotal",
        "Tap a service or item to add it" => "Ketuk layanan atau item untuk menambahkan",
        "Tax" => "Pajak",
        "Tax %" => "Pajak %",
        "Tax name" => "Nama pajak",
        "Template" => "Template",
        "Terminal" => "Terminal",
        "Terminal ID" => "Terminal ID",
        "Test print" => "Tes cetak",
        "Test receipt printed" => "Struk tes dicetak",
        "Test receipt sent to the printer" => "Struk tes dikirim ke printer",
        "Text" => "Teks",
        "Text placeholders" => "Placeholder teks",
        "Text style" => "Gaya teks",
        "Thank you for your visit!" => "Terima kasih atas kunjungan Anda!",
        "Thank you!" => "Terima kasih!",
        "Thank-you message" => "Pesan terima kasih",
        "Thank-you message (for receipt text)" => "Pesan terima kasih (untuk teks struk)",
        "Thickness (mm)" => "Ketebalan (mm)",
        "This logo is only for the app's top bar. The receipt logo is set in Receipt design." => "Logo ini hanya untuk bilah atas aplikasi. Logo struk diatur di Desain struk.",
        "This month" => "Bulan ini",
        "This shows on your receipts." => "Ini tampil di struk Anda.",
        "Today" => "Hari ini",
        "Token path" => "Path token",
        "Top bar logo updated" => "Logo bilah atas diperbarui",
        "Top sellers" => "Terlaris",
        "Top-left corner shows" => "Pojok kiri atas menampilkan",
        "Total" => "Total",
        "Total Price" => "Total Harga",
        "Track stock for this item" => "Lacak stok item ini",
        "Tracked" => "Dilacak",
        "Try again" => "Coba lagi",
        "Turn on cash or pick a QRIS gateway, otherwise you can't take payments." => "Aktifkan tunai atau pilih gateway QRIS, jika tidak Anda tidak bisa menerima pembayaran.",
        "Type a percentage between 0 and 100" => "Ketik persentase antara 0 dan 100",
        "Type a quantity" => "Ketik jumlah",
        "Type an amount first" => "Ketik nominal dulu",
        "Type the new price" => "Ketik harga baru",
        "USB / Serial port" => "USB / port serial",
        "Update failed: {}" => "Pembaruan gagal: {}",
        "Update now" => "Perbarui sekarang",
        "Updates" => "Pembaruan",
        "Version {}" => "Versi {}",
        "Waiting for payment…" => "Menunggu pembayaran…",
        "Warn when at or below" => "Peringatkan jika sama atau di bawah",
        "Welcome" => "Selamat datang",
        "White on black" => "Putih di atas hitam",
        "Width" => "Lebar",
        "Windows: COM3 or a shared printer like \\\\PC-NAME\\Receipt. macOS: /dev/cu.usbserial-…  Linux: /dev/usb/lp0" => "Windows: COM3 atau printer bersama seperti \\\\NAMA-PC\\Struk. macOS: /dev/cu.usbserial-…  Linux: /dev/usb/lp0",
        "You have the latest version" => "Anda sudah memakai versi terbaru",
        "You're ready" => "Siap digunakan",
        "Your data is stored on this computer in {}" => "Data Anda disimpan di komputer ini di {}",
        "Your order" => "Pesanan Anda",
        "Your private key (PEM)" => "Private key Anda (PEM)",
        "Your store" => "Toko Anda",
        "e.g. 30 min, Large, With rice" => "mis. 30 menit, Besar, Pakai nasi",
        "e.g. Kopi Susu" => "mis. Kopi Susu",
        "https://… (from Netzme)" => "https://… (dari Netzme)",
        "number of sales" => "jumlah transaksi",
        "peak {}" => "puncak {}",
        "per customer" => "per pelanggan",
        "short {}" => "kurang {}",
        "{} after discounts" => "{} setelah diskon",
        "{} discounts given" => "{} total diskon",
        "{} each" => "{} /satuan",
        "{} in stock" => "{} di stok",
        "{} is out of stock" => "Stok {} habis",
        "{} items" => "{} item",
        "{} left" => "sisa {}",
        "{} off · was {}" => "diskon {} · dari {}",
        "{} · {} each" => "{} · {} /satuan",
        "↶ Undo" => "↶ Batal",
        "↷ Redo" => "↷ Ulangi",
        "＋ Add stock" => "＋ Tambah stok",
        "＋ New item" => "＋ Item baru",
        "My Store" => "Toko Saya",
        "Yesterday" => "Kemarin",
        "This week" => "Minggu ini",
        "Last week" => "Minggu lalu",
        "Last month" => "Bulan lalu",
        "This year" => "Tahun ini",
        "Last year" => "Tahun lalu",
        "Custom dates…" => "Tanggal lain…",
        "Pick a day or a range" => "Pilih tanggal atau rentang",
        "Export Excel ({})" => "Ekspor Excel ({})",
        "Period" => "Periode",
        "SKU / code" => "SKU / kode",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_and_fills() {
        set_lang(Lang::Id);
        assert_eq!(tr("Change"), "Kembalian");
        assert_eq!(tr("not in table"), "not in table");
        assert_eq!(ftr("Short by {}", &[&"Rp 5.000"]), "Kurang Rp 5.000");
        set_lang(Lang::En);
        assert_eq!(tr("Change"), "Change");
        assert_eq!(ftr("{} · {} each", &[&"30 min", &"Rp 1"]), "30 min · Rp 1 each");
        set_lang(Lang::Id);
    }
}
