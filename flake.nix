{
  description = "Rhystic Tracker — native MTG Arena match tracker, live HUD, and deck analysis";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      devShells = forAllSystems (pkgs:
        let
          inherit (pkgs) lib stdenv;

          # WebKitGTK and the GTK stack Tauri v2 links against on Linux. None of this
          # applies to the macOS build, which uses the system WKWebView.
          linuxDeps = lib.optionals stdenv.hostPlatform.isLinux (with pkgs; [
            webkitgtk_4_1
            gtk3
            libsoup_3
            librsvg
            libayatana-appindicator
            glib-networking
            openssl
          ]);
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              cargo
              rustc
              rustfmt
              clippy
              nodejs_22
              cargo-tauri
            ] ++ lib.optionals stdenv.hostPlatform.isLinux [ pkg-config wrapGAppsHook3 ];

            buildInputs = linuxDeps;

            # WebKitGTK resolves TLS through a GIO module, which Nix does not place on a
            # default search path. Without this every https:// request made *from inside
            # the webview* fails, and the failure never reaches the page — it just hangs
            # or returns a network error. The app fetches Scryfall card art and 17Lands
            # ratings from the frontend rather than from Rust, so this is load-bearing,
            # not a nicety.
            GIO_EXTRA_MODULES = lib.optionalString stdenv.hostPlatform.isLinux
              "${pkgs.glib-networking}/lib/gio/modules";

            # src-tauri/src/main.rs already sets WEBKIT_DISABLE_DMABUF_RENDERER and
            # GDK_BACKEND before GTK initialises, so they are deliberately absent here.

            shellHook = lib.optionalString stdenv.hostPlatform.isLinux ''
              echo "Rhystic Tracker dev shell — npm install && npm run tauri dev"
            '';
          };
        });
    };
}
