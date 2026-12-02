function Get-DeviceAdvice($device) {
    switch ([int]$device.Code) {
        0  { return '' }
        10 { return 'El dispositivo no pudo iniciar. Instala el controlador compatible si aparece. Si el error empezó al actualizar, prueba Volver al controlador anterior.' }
        14 { return 'Windows pidió un reinicio. Reinicia el equipo y abre PointPC para comprobar el resultado.' }
        22 { return 'El dispositivo está deshabilitado. Si lo necesitas, actívalo en el Administrador de dispositivos y vuelve a revisar.' }
        28 { return 'Falta el controlador. Busca un paquete compatible o consulta el sitio oficial del fabricante.' }
        31 { return 'Windows no pudo cargar el controlador. Prueba un paquete compatible o vuelve al controlador anterior si el error empezó al actualizar.' }
        32 { return 'El servicio del controlador está deshabilitado. Consulta el soporte oficial antes de cambiar servicios de Windows.' }
        43 { return 'El dispositivo informó un fallo. Si es externo, conéctalo directamente en otro puerto. Si empezó tras actualizar, prueba recuperar el controlador anterior.' }
        45 { return 'El dispositivo está desconectado. Conéctalo si aún lo usas. Si ya lo retiraste, revísalo en Buscar residuos.' }
        52 { return 'Windows no pudo verificar la firma. Usa un controlador firmado del fabricante y conserva activada la verificación de firmas.' }
        default { return "Windows informó el código $($device.Code). Abre el Administrador de dispositivos para revisar el estado y los eventos." }
    }
}

function Test-DriverRollbackDevice($device) {
    return $device -and $device.Version -and $device.Instance -match '^(PCI|USB|HID|HDAUDIO|ACPI|BTHENUM)\\' -and
        $device.Code -notin @(14,22,28,45) -and
        $device.Class -in @('Net','Bluetooth','MEDIA','Display','HIDClass','Mouse','Keyboard','Image','Camera','Printer','System','USB')
}

function Restore-DeviceDriver($device, $progress) {
    $progress.Text = "Buscando el controlador anterior de $($device.Name)…"
    $inventory = Get-DriverInventory $progress
    $current = $inventory.Devices | Where-Object Instance -eq $device.Instance | Select-Object -First 1
    if (-not (Test-DriverRollbackDevice $current) -or $current.Version -ne $device.Version -or $current.Inf -ne $device.Inf) {
        throw 'El dispositivo o su controlador activo cambió. Vuelve a revisar antes de recuperar la versión anterior.'
    }
    if (-not ('PointPC.NativeDriverRecovery' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
namespace PointPC {
    public static class NativeDriverRecovery {
        [StructLayout(LayoutKind.Sequential)]
        private struct DeviceInfo {
            public int Size;
            public Guid ClassGuid;
            public uint DeviceInstance;
            public IntPtr Reserved;
        }
        [DllImport("setupapi.dll", SetLastError = true)]
        private static extern IntPtr SetupDiCreateDeviceInfoList(IntPtr classGuid, IntPtr parent);
        [DllImport("setupapi.dll", EntryPoint = "SetupDiOpenDeviceInfoW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool SetupDiOpenDeviceInfo(IntPtr list, string id, IntPtr parent, uint flags, ref DeviceInfo device);
        [DllImport("setupapi.dll")]
        private static extern bool SetupDiDestroyDeviceInfoList(IntPtr list);
        [DllImport("newdev.dll", SetLastError = true)]
        private static extern bool DiRollbackDriver(IntPtr list, ref DeviceInfo device, IntPtr parent, uint flags, out bool reboot);

        public static int RollBack(string id, out bool reboot) {
            reboot = false;
            IntPtr list = SetupDiCreateDeviceInfoList(IntPtr.Zero, IntPtr.Zero);
            if (list == new IntPtr(-1)) return Marshal.GetLastWin32Error();
            try {
                var device = new DeviceInfo { Size = Marshal.SizeOf(typeof(DeviceInfo)) };
                if (!SetupDiOpenDeviceInfo(list, id, IntPtr.Zero, 0, ref device)) return Marshal.GetLastWin32Error();
                return DiRollbackDriver(list, ref device, IntPtr.Zero, 1, out reboot) ? 0 : Marshal.GetLastWin32Error();
            } finally {
                SetupDiDestroyDeviceInfoList(list);
            }
        }
    }
}
'@
    }
    $progress.Text = 'Pidiendo a Windows que restaure el controlador anterior…'
    $reboot = $false
    $code = [PointPC.NativeDriverRecovery]::RollBack($current.Instance,[ref]$reboot)
    if ($code -eq 259) { return [pscustomobject]@{ NoBackup=$true; Inventory=$inventory } }
    if ($code) { throw ([ComponentModel.Win32Exception]::new($code)) }
    $after = $null
    try { $after = Get-DriverInventory $progress } catch { }
    [pscustomobject]@{ Inventory=$after; Reboot=$reboot; Instance=$current.Instance }
}
