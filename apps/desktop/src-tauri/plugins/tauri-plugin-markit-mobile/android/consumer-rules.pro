# Add project specific ProGuard rules here.

# ffmpeg-kit-maintained's own static init (FFmpegKitConfig.<clinit>)
# references com.arthenica.smartexception.java.Exceptions directly, and
# its native methods bind to exact JNI signatures — confirmed on a real
# R8-minified release build (not just debug, where isMinifyEnabled=false
# never exercises this) that without these keep rules, R8 strips the
# smartexception classes as "unreachable" (they're loaded via a path R8's
# static analysis doesn't trace) and the first ffmpeg call crashes with
# NoClassDefFoundError. Keep both packages whole rather than risk the
# shrinker guessing wrong on some future version too.
-keep class com.arthenica.** { *; }
-dontwarn com.arthenica.**
