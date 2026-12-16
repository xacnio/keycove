# JNA and the UniFFI bindings find their classes and fields by name.
-dontwarn java.awt.**
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class uniffi.keycove_mobile.** { *; }
