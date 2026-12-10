fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=launcher.rc");
        println!("cargo:rerun-if-changed=../../docs/brand/icon/jaal.ico");
        embed_resource::compile("launcher.rc", embed_resource::NONE)
            .manifest_required()
            .expect("the Windows launcher and Velopack stub need the jaal icon");
    }
}
