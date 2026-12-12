//! Indonesian / English text for the dashboard.

pub fn t(lang: &str, key: &str) -> &'static str {
    let id = lang != "en";
    macro_rules! pick {
        ($($k:literal => $id:literal, $en:literal;)*) => {
            match key { $($k => if id { $id } else { $en },)* _ => "?" }
        };
    }
    pick! {
        "sign_in" => "Masuk", "Sign in";
        "sign_in_hint" => "Masuk untuk mengelola toko Anda.", "Sign in to manage your store.";
        "username" => "Nama pengguna", "Username";
        "password" => "Kata sandi", "Password";
        "wrong_login" => "Nama pengguna atau kata sandi salah.", "Wrong username or password.";
        "too_many" => "Terlalu banyak percobaan. Coba lagi dalam 5 menit.", "Too many attempts. Try again in 5 minutes.";
        "offline" => "Kasir tidak terhubung. Pastikan aplikasi kasir menyala.", "Can't reach the POS. Make sure the app is running.";
        "dashboard" => "Dasbor", "Dashboard";
        "items" => "Barang", "Items";
        "sales" => "Penjualan", "Sales";
        "settings" => "Pengaturan", "Settings";
        "sign_out" => "Keluar", "Sign out";
        "today" => "Hari ini", "Today";
        "yesterday" => "Kemarin", "Yesterday";
        "last7" => "7 hari", "7 days";
        "thismonth" => "Bulan ini", "This month";
        "lastmonth" => "Bulan lalu", "Last month";
        "thisyear" => "Tahun ini", "This year";
        "all" => "Semua", "All time";
        "custom" => "Rentang…", "Range…";
        "from" => "Dari", "From";
        "to" => "Sampai", "To";
        "revenue" => "Pendapatan", "Revenue";
        "customers" => "Pelanggan", "Customers";
        "average" => "Rata-rata transaksi", "Average sale";
        "items_sold" => "Barang terjual", "Items sold";
        "discounts" => "Diskon diberikan", "Discounts given";
        "cash" => "Tunai", "Cash";
        "qris" => "QRIS", "QRIS";
        "revenue_over_time" => "Pendapatan", "Revenue over time";
        "top_sellers" => "Terlaris", "Top sellers";
        "low_stock" => "Stok menipis", "Low stock";
        "nothing_yet" => "Belum ada penjualan.", "No sales yet.";
        "all_stocked" => "Semua stok aman.", "Everything is in stock.";
        "search" => "Cari barang", "Search items";
        "new_item" => "Barang baru", "New item";
        "edit_item" => "Ubah barang", "Edit item";
        "name" => "Nama", "Name";
        "price" => "Harga", "Price";
        "price_hint" => "0 = kasir mengetik harga saat menjual", "0 = cashier types the price when selling";
        "note" => "Catatan", "Note";
        "sku" => "SKU / kode", "SKU / code";
        "track_stock" => "Lacak stok", "Track stock";
        "stock" => "Stok", "Stock";
        "low_at" => "Peringatan stok di", "Low-stock alert at";
        "open_price" => "Harga bebas", "Open price";
        "save" => "Simpan", "Save";
        "cancel" => "Batal", "Cancel";
        "delete" => "Hapus", "Delete";
        "delete_q" => "Hapus barang ini?", "Delete this item?";
        "saved" => "Tersimpan", "Saved";
        "deleted" => "Dihapus", "Deleted";
        "no_items" => "Belum ada barang.", "No items yet.";
        "export" => "Ekspor Excel", "Export Excel";
        "receipt" => "Struk", "Receipt";
        "time" => "Waktu", "Time";
        "payment" => "Pembayaran", "Payment";
        "total" => "Total", "Total";
        "showing_recent" => "Menampilkan 50 transaksi terakhir dalam rentang ini.", "Showing the latest 50 sales in this range.";
        "store" => "Toko", "Store";
        "store_name" => "Nama toko", "Store name";
        "address" => "Alamat", "Address";
        "phone" => "Telepon", "Phone";
        "footer" => "Catatan kaki struk", "Receipt footer";
        "language" => "Bahasa", "Language";
        "money" => "Uang & pajak", "Money & tax";
        "currency_symbol" => "Simbol mata uang", "Currency symbol";
        "decimals" => "Desimal", "Decimals";
        "dot_thousands" => "Titik sebagai pemisah ribuan (1.000)", "Dot as thousands separator (1.000)";
        "tax_percent" => "Pajak %", "Tax %";
        "tax_label" => "Nama pajak", "Tax name";
        "tax_inclusive" => "Harga sudah termasuk pajak", "Prices include tax";
        "discount_presets" => "Pilihan diskon % (pisahkan koma)", "Discount choices % (comma separated)";
        "max_discount" => "Diskon maksimal %", "Maximum discount %";
        "payments" => "Pembayaran", "Payments";
        "cash_enabled" => "Terima tunai", "Accept cash";
        "gateway" => "QRIS", "QRIS";
        "none" => "Tidak ada", "None";
        "production" => "Mode produksi (uang sungguhan)", "Production mode (real money)";
        "keys_note" => "Kunci API pembayaran hanya bisa diubah di aplikasi kasir.", "Payment API keys can only be changed in the POS app.";
        "receipt_prefix" => "Awalan nomor struk", "Receipt number prefix";
        "block_oos" => "Tolak penjualan saat stok habis", "Block sales when out of stock";
        "account" => "Akun dasbor", "Dashboard account";
        "current_password" => "Kata sandi sekarang", "Current password";
        "new_password" => "Kata sandi baru", "New password";
        "confirm_password" => "Ulangi kata sandi baru", "Repeat new password";
        "change_password" => "Ganti kata sandi", "Change password";
        "password_changed" => "Kata sandi diganti. Perangkat lain telah dikeluarkan.", "Password changed. Other devices were signed out.";
        "password_short" => "Minimal 8 karakter.", "At least 8 characters.";
        "password_mismatch" => "Kata sandi tidak sama.", "Passwords don't match.";
        "wrong_password" => "Kata sandi sekarang salah.", "Current password is wrong.";
        "error" => "Terjadi kesalahan", "Something went wrong";
        "name_required" => "Nama wajib diisi.", "Name is required.";
        "light" => "Mode terang", "Light mode";
        "dark" => "Mode gelap", "Dark mode";
    }
}
