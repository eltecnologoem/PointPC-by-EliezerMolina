using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Windows.Forms;

[assembly: AssemblyProduct("PointPC by EliezerMolina")]
[assembly: AssemblyTitle("PointPC")]
[assembly: AssemblyCompany("Eliezer Molina")]
[assembly: AssemblyFileVersion("1.0.0.0")]
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: AssemblyInformationalVersion("1.0")]

internal static class PointPCLauncher
{
    private const string Title = "PointPC by EliezerMolina";

    [STAThread]
    private static int Main(string[] args)
    {
        var mode = args.Length == 1 ? args[0] : "";
        var diagnostic = mode == "-CheckStartup" || mode == "-CheckReview";
        try
        {
            if (args.Length > 1 || (mode != "" && mode != "-SoloRevision" &&
                mode != "-Elevado" && !diagnostic))
                throw new ArgumentException("Opción de arranque desconocida.");

            var exe = Assembly.GetExecutingAssembly().Location;
            var folder = Path.GetDirectoryName(exe);
            bool admin;
            using (var identity = WindowsIdentity.GetCurrent())
                admin = new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);

            if (mode == "-Elevado" && !admin)
                throw new InvalidOperationException("Windows no concedió el permiso de administrador.");

            if (!admin && mode == "" && StartElevated(exe, folder))
                return 0;

            return RunApp(exe, diagnostic ? mode : (admin ? "-Elevado" : "-SoloRevision"), admin);
        }
        catch (Exception error)
        {
            if (!diagnostic)
                MessageBox.Show(error.Message, Title, MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }

    private static bool StartElevated(string exe, string folder)
    {
        try
        {
            // Elevate this graphical launcher, never the console interpreter.
            using (var child = Process.Start(new ProcessStartInfo(exe, "-Elevado")
            {
                WorkingDirectory = folder,
                UseShellExecute = true,
                Verb = "runas"
            }))
                return child != null;
        }
        catch (Win32Exception error)
        {
            // A dismissed prompt or a denied elevation still permits a read-only session.
            if (error.NativeErrorCode == 1223 || error.NativeErrorCode == 5)
                return false;
            throw;
        }
    }

    private static string CreatePrivateFolder(bool admin)
    {
        var security = new DirectorySecurity();
        var owner = new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null);
        if (!admin)
            using (var identity = WindowsIdentity.GetCurrent())
                owner = identity.User;
        security.SetAccessRuleProtection(true, false);
        security.SetOwner(owner);
        foreach (var sid in new[] { owner, new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null) })
            security.AddAccessRule(new FileSystemAccessRule(sid, FileSystemRights.FullControl,
                InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));

        var parent = admin ? Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData) : Path.GetTempPath();
        var folder = Path.Combine(parent, "PointPC-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder, security);
        return folder;
    }

    private static int RunApp(string launcher, string mode, bool admin)
    {
        var folder = CreatePrivateFolder(admin);
        try
        {
            // The publisher signature covers every script and resource executed by the launcher.
            using (var payload = Assembly.GetExecutingAssembly().GetManifestResourceStream("PointPC.Payload.zip"))
            using (var archive = new ZipArchive(payload))
            {
                foreach (var entry in archive.Entries)
                {
                    var file = Path.GetFullPath(Path.Combine(folder, entry.FullName));
                    if (!file.StartsWith(folder + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) ||
                        String.IsNullOrEmpty(entry.Name))
                        throw new InvalidDataException("El contenido de PointPC no es válido.");
                    Directory.CreateDirectory(Path.GetDirectoryName(file));
                    entry.ExtractToFile(file);
                }
            }
            var script = Path.Combine(folder, "Arranque.ps1");
            var interpreter = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
            var arguments = "-NoProfile -STA -ExecutionPolicy Bypass -File \"" + script + "\" " + mode +
                " -LauncherPath \"" + launcher + "\"";
            using (var app = Process.Start(new ProcessStartInfo(interpreter, arguments)
            {
                WorkingDirectory = folder,
                UseShellExecute = false,
                CreateNoWindow = true
            }))
            {
                if (app == null)
                    throw new InvalidOperationException("No se pudo iniciar PointPC.");
                app.WaitForExit();
                return app.ExitCode;
            }
        }
        finally
        {
            try { Directory.Delete(folder, true); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
    }
}
