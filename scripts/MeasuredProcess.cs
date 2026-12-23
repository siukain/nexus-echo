using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;

// Win10+ atomic job membership: child code and its descendants cannot run
// between launch and accounting. Only the three standard handles are shared.
public sealed class MeasuredProcess {
    [StructLayout(LayoutKind.Sequential)]
    struct Startup {
        public int cb;
        public IntPtr reserved, desktop, title;
        public uint x,y,width,height,charsX,charsY,fill,flags;
        public ushort show,bytes;
        public IntPtr reserved2, input, output, error, attributes;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Info { public IntPtr process, thread; public int pid,tid; }
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool InitializeProcThreadAttributeList(IntPtr list,int count,int flags,ref IntPtr size);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool UpdateProcThreadAttribute(IntPtr list,uint flags,IntPtr key,IntPtr data,IntPtr size,IntPtr prev,IntPtr len);
    [DllImport("kernel32.dll")]
    static extern void DeleteProcThreadAttributeList(IntPtr list);
    [DllImport("kernel32.dll",SetLastError=true,CharSet=CharSet.Unicode)]
    static extern bool CreateProcessW(string exe,StringBuilder cmd,IntPtr pa,IntPtr ta,bool inherit,uint flags,
        IntPtr environment,string cwd,ref Startup startup,out Info result);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr handle);

    public Process Child;
    public StreamWriter Input;
    public StreamReader Output, Error;
    public static MeasuredProcess Launch(IntPtr job,string exe,string[] args) {
        var cmd = new StringBuilder();
        foreach(string value in System.Linq.Enumerable.Prepend(args,exe)) {
            if (value.Contains('"') || value.EndsWith("\\")) throw new ArgumentException("Unexpected benchmark argument");
            cmd.Append('"').Append(value).Append("\" ");
        }
        var stdin=new AnonymousPipeServerStream(PipeDirection.Out,HandleInheritability.Inheritable);
        var stdout=new AnonymousPipeServerStream(PipeDirection.In,HandleInheritability.Inheritable);
        var stderr=new AnonymousPipeServerStream(PipeDirection.In,HandleInheritability.Inheritable);
        IntPtr size=IntPtr.Zero;
        InitializeProcThreadAttributeList(IntPtr.Zero,2,0,ref size);
        var list=Marshal.AllocHGlobal(size);
        var values=Marshal.AllocHGlobal(4*IntPtr.Size);
        bool initialized=false;
        Info result=default;
        try {
            if(!InitializeProcThreadAttributeList(list,2,0,ref size)) throw new Win32Exception();
            initialized=true;
            var si=new Startup {
                cb=Marshal.SizeOf<Startup>(),flags=0x100,attributes=list,
                input=stdin.ClientSafePipeHandle.DangerousGetHandle(),
                output=stdout.ClientSafePipeHandle.DangerousGetHandle(),
                error=stderr.ClientSafePipeHandle.DangerousGetHandle()
            };
            Marshal.Copy(new[]{si.input,si.output,si.error,job},0,values,4);
            if(!UpdateProcThreadAttribute(list,0,(IntPtr)0x20002,values,(IntPtr)(3*IntPtr.Size),IntPtr.Zero,IntPtr.Zero)
                || !UpdateProcThreadAttribute(list,0,(IntPtr)0x2000d,values+3*IntPtr.Size,(IntPtr)IntPtr.Size,IntPtr.Zero,IntPtr.Zero))
                throw new Win32Exception();
            const uint extended=0x80000, noWindow=0x08000000;
            if(!CreateProcessW(exe,cmd,IntPtr.Zero,IntPtr.Zero,true,extended|noWindow,IntPtr.Zero,null,ref si,out result))
                throw new Win32Exception();
            stdin.DisposeLocalCopyOfClientHandle();
            stdout.DisposeLocalCopyOfClientHandle();
            stderr.DisposeLocalCopyOfClientHandle();
            var child=Process.GetProcessById(result.pid);
            _=child.Handle; // retain exit status even if it exits before the next sample
            return new MeasuredProcess { Child=child,
                Input=new StreamWriter(stdin,new UTF8Encoding(false)){AutoFlush=true},
                Output=new StreamReader(stdout), Error=new StreamReader(stderr) };
        } catch {
            stdin.Dispose();stdout.Dispose();stderr.Dispose();
            throw;
        } finally {
            if(result.thread!=IntPtr.Zero) CloseHandle(result.thread);
            if(result.process!=IntPtr.Zero) CloseHandle(result.process);
            if(initialized) DeleteProcThreadAttributeList(list);
            Marshal.FreeHGlobal(list);
            Marshal.FreeHGlobal(values);
        }
    }
}
