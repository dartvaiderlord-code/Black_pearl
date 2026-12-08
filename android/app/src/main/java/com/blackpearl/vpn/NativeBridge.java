package com.blackpearl.vpn;
final class NativeBridge {
    static { System.loadLibrary("easytier_android_jni"); }
    static native int start(String config);
    static native int tun(int fd);
    static native int stop();
    static native String snapshot();
}
