# PointPC nativo

Aplicación Rust de escritorio para Windows x64. Integra la interfaz, el motor y la ayuda en un EXE con el runtime estático.

Desde una consola de desarrollo x64 de Visual Studio con Rust y el SDK de Windows:

    cargo test --release --locked --target x86_64-pc-windows-msvc
    cargo build --release --locked --target x86_64-pc-windows-msvc

La interfaz se abre con `target\x86_64-pc-windows-msvc\release\PointPC.exe`. La opción `--solo-revision` abre la interfaz sin solicitar elevación. Las pruebas de hardware detalladas están en `..\tests\Verificar-Nativo.ps1`.

Los recursos de marca y la guía se incorporan desde `..\src\assets`. El visor usa DirectX 12 y el compilador de shaders que viene con Windows.
