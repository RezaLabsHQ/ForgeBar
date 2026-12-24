//! Gives forgebar.exe its icon and version details. Other systems need nothing here.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo/forgebar.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/logo/forgebar.ico");
        res.set("ProductName", "ForgeBar");
        res.set("FileDescription", "ForgeBar");
        res.set("CompanyName", "RezaLabsHQ");
        res.set("LegalCopyright", "Copyright (c) 2026 RezaLabsHQ");
        res.compile().expect("the Windows icon could not be added");
    }
}
