package com.blackpearl.vpn;
final class NativeBridge {
    static { System.loadLibrary("black_pearl_mesh"); }
    static native int start(String code,String stun);
    static native int accept(String answer);
    static native int attach(int fd);
    static native int poll();
    static native String snapshot();
    static native void stop();
}
