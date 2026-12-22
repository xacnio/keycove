# JNA and the UniFFI bindings find their classes and fields by name.
-dontwarn java.awt.**
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class uniffi.keycove_mobile.** { *; }
# The source is public, so names hide nothing; they make the crashes in a problem report readable.
-dontobfuscate
-keepattributes SourceFile,LineNumberTable
