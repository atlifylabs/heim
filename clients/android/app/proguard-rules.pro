# Keep BoltFFI JNI bindings and callback classes intact for JNI_OnLoad.
-keep class com.atlify.heim.ffi.** { *; }
-keep interface com.atlify.heim.ffi.** { *; }
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod
