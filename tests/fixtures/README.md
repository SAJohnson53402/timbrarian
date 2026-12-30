Two small plug-in files for the tests. `vst2.dll` has the entry point of a VST2 plug-in, `other.dll`
doesn't. Neither does anything. Build them again with:

    x86_64-w64-mingw32-gcc -shared -nostdlib -s -DNAME=VSTPluginMain -o vst2.dll plugin.c
    x86_64-w64-mingw32-gcc -shared -nostdlib -s -DNAME=helper -o other.dll plugin.c
