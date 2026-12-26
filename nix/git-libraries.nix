# The libraries our Rust programs take straight from git, by commit.
#
# With their hashes written here, a computer that updates downloads only the
# finished programs. Without them nix clones each library's whole history
# (hundreds of megabytes) just to work out that it needs none of it.
#
# After changing a git library, add its new commit:
#   nix run nixpkgs#nix-prefetch-git -- --fetch-submodules --url URL --rev COMMIT
{ lib }:
let
  hashes = {
    # https://github.com/AerynOS/locales-rs
    "c53fb77280fea544752373ab0e99209b4e90b8ff" = "sha256-f/Crqn2JxQg/JBw8u0e/oW+u4/ptEeA9coI2eNSoui0=";
    # https://github.com/iced-rs/cryoglyph.git
    "e429a025df36ab8145708acb309080ae3deec17a" = "sha256-10JUHl1ktbqLaReuiU3HPa4r2KvsoryyJoF3BFoge3U=";
    # https://github.com/jackpot51/rust-atomicwrites
    "043ab4859d53ffd3d55334685303d8df39c9f768" = "sha256-QZSuGPrJXh+svMeFWqAXoqZQxLq/WfIiamqvjJNVhxA=";
    # https://github.com/pop-os/cosmic-bg
    "91d525b7310f5a497c9fd09a25d2710eb9f8a6f7" = "sha256-nXYCSgO5H1XwaefGft5g6pqJlFHCJJ1sZBna6zopDg8=";
    # https://github.com/pop-os/cosmic-comp
    "742b800b518f0dafd89d0c1ace4de4935334ed18" = "sha256-UzrTuI0mzbshUZuX7k72qL02DvQy3UPWHlbJ57URRyg=";
    # https://github.com/pop-os/cosmic-idle
    "21e983c63e75640ab0055495e768a5c616742c19" = "sha256-+UgxU3jlNJa6Io6p5dDlslI8xIrRExwkjMzAm0tRqMc=";
    # https://github.com/pop-os/cosmic-mime-apps
    "8fc81e8857e46c018ea21ab985aaf30ac853c007" = "sha256-U8PUaIo3340M1VlKcwo7uvFwwRw0bNAzRJKOpMWEtlk=";
    # https://github.com/pop-os/cosmic-osk
    "3a4800a10b03efac1684817238922db5d6746403" = "sha256-Xf8d9c/pVeP5lpruB77onfJM8P5FPUNpmb5EZUhfI2Q=";
    # https://github.com/pop-os/cosmic-panel
    "3ce6ce1cec97669f91e809962d9446aaefe8a06e" = "sha256-XoWZqGAGZcPuU73r0utpst0vJwVNkvUAEpegpT3/m5k=";
    # https://github.com/pop-os/cosmic-panel
    "7e3dc12e50d80181b8f935a33e5896e3a76ec096" = "sha256-dOoCSxd1rNvo1L2bmdtGsW+qzuJEqs60qwTR4znv0PY=";
    # https://github.com/pop-os/cosmic-protocols
    "c0cff4db14c37ed954983158e4055aa94c7741d9" = "sha256-FL2YkCVrJ6JWUGMDg+jJJa51oar/PWDfgPgCyjcv6gk=";
    # https://github.com/pop-os/cosmic-randr
    "85efc7febb99876094cf90af6dbce0927ad8cca7" = "sha256-HgKnDKq7jbFV8+jyiotKL+Dwk1MYdXtB1FtdBh+37oQ=";
    # https://github.com/pop-os/cosmic-settings-daemon
    "8844464b01d38bee68ed7da6083bf6dbaad71941" = "sha256-h98tsIrnJoyHNy4KMLMPMeyR/d2aFVZbrq4gZ60Vzvs=";
    # https://github.com/pop-os/dbus-settings-bindings
    "eed01dd3609e90e3c8cd043656734c500956c793" = "sha256-LYIR+qK+hCBVV+bfVWz2jvH5fGvfNTcryKqfe5n8Gog=";
    # https://github.com/pop-os/freedesktop-icons
    "ab4c57b8e416c6af9297cb04d101889896fd9a92" = "sha256-tPriTi5L0mFMHjo5xpF5cmKGHqlX3WUO7EZAgVdBpS4=";
    # https://github.com/pop-os/libcosmic
    "430f3d48a97d8779f9c1985473912e594ccca1ae" = "sha256-G90ZcQXnGnDWY39JvJw4lrVa8uFgpLjqFvw/L9JYhi8=";
    # https://github.com/pop-os/smithay-clipboard
    "859b02c88f45c554049a67c6ddeec1692ce0e20b" = "sha256-GojAFRbhJcP0Rpr+v9WOivgW9x38PZdeBWTbMhkDB3A=";
    # https://github.com/pop-os/softbuffer
    "c2b2c19ddb38ff17495643699f97cb1f2064a1be" = "sha256-9Ret/nfieBFl4yJ9TddyWsSuS7sI4QAza/TZrxYMb+I=";
    # https://github.com/pop-os/window_clipboard.git
    "f68595ee0e62fbd6589f4709b5aaa5c3c7ea5f6c" = "sha256-WO3JFbE+6ESRAfkxrnEFeZyGuhUHLOKOVHcGQyHwoK0=";
    # https://github.com/pop-os/winit.git
    "9567503d34130113e36b0167a2b8829c3756e429" = "sha256-/H+D2Szeaufte6gbGQelOcvU4JhncJ9k9XTFr0q7PTw=";
    # https://github.com/wash2/accesskit
    "6c20249d3b9fd45e7002efad9f6b6171a9257912" = "sha256-6TWK4HXc2a4XSf13/nksZoihMqZurQ7tBGY8+2DaPuY=";
    # https://github.com/wash2/atspi
    "e1e6e8bcd781a3155a9ff7e0b1e5193e5587f94c" = "sha256-iWDzfTCa+DSGFYcegOMSpUsQCxXNZHJY1cFXG1vaEB0=";
  };
in
# For importCargoLock's `outputHashes`: every git package in this lock file.
lockFile:
let
  packages = (builtins.fromTOML (builtins.readFile lockFile)).package;
  fromGit = lib.filter (p: lib.hasPrefix "git+" (p.source or "")) packages;
  commit = p: lib.last (lib.splitString "#" p.source);
in
lib.listToAttrs (map (p: lib.nameValuePair "${p.name}-${p.version}" (hashes.${commit p}
  or (throw "nix/git-libraries.nix has no hash for ${p.name} (${p.source})"))) fromGit)
