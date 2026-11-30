# Everything a physical (or virtual) desktop computer needs beyond Iliada's
# own services: networking, sound, bluetooth, firmware, boot loader.
{ config, lib, pkgs, ... }:
let
  cfg = config.iliada.workstation;
in
{
  options.iliada.workstation.enable = lib.mkOption {
    type = lib.types.bool;
    default = config.iliada.desktop.enable;
    defaultText = lib.literalExpression "config.iliada.desktop.enable";
    description = "Sensible defaults for a desktop computer.";
  };

  config = lib.mkIf cfg.enable {
    # The boot loader is GRUB with Iliada's boot menu (boot-menu.nix).
    boot.loader.efi.canTouchEfiVariables = lib.mkDefault true;
    hardware.enableRedistributableFirmware = lib.mkDefault true;
    networking.networkmanager.enable = lib.mkDefault true;
    services.pipewire = {
      enable = lib.mkDefault true;
      alsa.enable = lib.mkDefault true;
      pulse.enable = lib.mkDefault true;
    };
    security.rtkit.enable = lib.mkDefault true;
    hardware.bluetooth.enable = lib.mkDefault true;
    services.fwupd.enable = lib.mkDefault true;
    # Laptops: power modes (Balanced, Power saver, Performance) in the
    # battery menu, and battery levels.
    services.power-profiles-daemon.enable = lib.mkDefault true;
    services.upower.enable = lib.mkDefault true;
    # Processor fixes from Intel and AMD, loaded at start-up (only the
    # matching one is used). The installer also detects the processor, but
    # the live system and a moved disk need both.
    hardware.cpu.intel.updateMicrocode = lib.mkDefault config.hardware.enableRedistributableFirmware;
    hardware.cpu.amd.updateMicrocode = lib.mkDefault config.hardware.enableRedistributableFirmware;
    zramSwap.enable = lib.mkDefault true;

    # Quick on modest computers too (4 GB, a spinning disk):
    # - Swap is compressed memory (zram), far quicker than the disk, so the
    #   kernel may use it before dropping files it would have to read back
    #   from disk; one page at a time, since zram has no seek to save.
    boot.kernel.sysctl = {
      "vm.swappiness" = lib.mkDefault 180;
      "vm.page-cluster" = lib.mkDefault 0;
    };
    # - On a spinning disk, BFQ serves the app in front first while
    #   something reads or writes in the background.
    boot.kernelModules = [ "bfq" ];
    services.udev.extraRules = ''
      ACTION=="add|change", KERNEL=="sd[a-z]|mmcblk[0-9]", ATTR{queue/rotational}=="1", ATTR{queue/scheduler}="bfq"
    '';
    # - Updates and app installs work in the background without slowing
    #   what the person is doing.
    nix.daemonCPUSchedPolicy = lib.mkDefault "batch";
    nix.daemonIOSchedClass = lib.mkDefault "idle";
    # - COSMIC's scheduler (it keeps the window in front quick) without
    #   execsnoop, a Python program that holds over 100 MB and compiles
    #   kernel code at every start; it looks at the process list instead.
    #   Its stock configuration otherwise (`settings` would replace it all).
    environment.etc."system76-scheduler/config.kdl" =
      lib.mkIf (config.services.system76-scheduler.enable && config.services.system76-scheduler.useStockConfig)
        {
          source = lib.mkForce (
            pkgs.runCommand "system76-scheduler-config.kdl" { } ''
              sed 's/^\([[:space:]]*\)execsnoop true/\1execsnoop false/' \
                ${config.services.system76-scheduler.package}/data/config.kdl > $out
              grep -q 'execsnoop false' $out
            ''
          );
        };

    nix.settings.experimental-features = [ "nix-command" "flakes" ];
    # Iliada's own programs, built once for every computer (Cloudflare R2;
    # scripts/push-cache.sh): updates download instead of compiling here.
    # Only what this key signed is accepted.
    nix.settings.substituters = [ "https://cache.iliada-os.com" ];
    nix.settings.trusted-public-keys = [ "cache.iliada-os.com-1:m3Nzs56JqFzorWcJP9N49LnaeHNyzdodpQE26xtwQXk=" ];
  };
}
