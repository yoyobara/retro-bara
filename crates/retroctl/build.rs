fn main() {
    // `include_dir!` sees edits to embedded files, but not files added to or removed from the
    // template, so rebuild whenever anything under it changes.
    println!("cargo:rerun-if-changed=template");
}
