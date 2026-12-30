// Builds csrc/vplay.c against the FFmpeg 6.1 headers in csrc/include and links the Brick's
// own FFmpeg libraries (libavcodec.so.60 …, copied into build/linklib from the device).
// On a PC it builds a stand-in that shows moving stripes, to try the screens.
fn main() {
    println!("cargo:rerun-if-changed=csrc/vplay.c");
    println!("cargo:rerun-if-changed=csrc/vstub.c");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("aarch64") {
        cc::Build::new().file("csrc/vstub.c").opt_level(2).compile("vplay");
        return;
    }
    cc::Build::new().file("csrc/vplay.c").include("csrc/include").opt_level(2).warnings(false).compile("vplay");
    for l in ["avformat", "avcodec", "swscale", "swresample", "avutil"] {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
}
