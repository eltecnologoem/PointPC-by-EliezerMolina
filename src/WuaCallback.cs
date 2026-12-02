using System.Runtime.InteropServices;

namespace PointPC
{
    // These two WUA callbacks only keep the asynchronous job registered.
    // Progress is read on the PowerShell worker through IDownloadJob.GetProgress.
    [ComVisible(true)]
    [Guid("77254866-9f5b-4c8e-b9e2-c77a8530d64b")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IDownloadCompletedCallback
    {
        void Invoke([MarshalAs(UnmanagedType.Interface)] object job,
                    [MarshalAs(UnmanagedType.Interface)] object args);
    }

    [ComVisible(true)]
    [Guid("8c3f1cdd-6173-4591-aebd-a56a53ca77c1")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IDownloadProgressChangedCallback
    {
        void Invoke([MarshalAs(UnmanagedType.Interface)] object job,
                    [MarshalAs(UnmanagedType.Interface)] object args);
    }

    [ComVisible(true)]
    [ClassInterface(ClassInterfaceType.None)]
    public sealed class WuaCallback : IDownloadCompletedCallback, IDownloadProgressChangedCallback
    {
        public void Invoke(object job, object args) { }
    }
}
