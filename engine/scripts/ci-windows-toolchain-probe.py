import os
from pathlib import Path
import subprocess
import sys
import winreg


checkout = Path(os.environ["JAAL_CHROMIUM_SRC"])
setup = checkout / "build/toolchain/win/setup_toolchain.py"
prefix = "[jaal-toolchain-probe]"
vs = Path(os.environ["vs2026_install"])
sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10"
windows = Path(os.environ["SystemRoot"])
runtime = f"{windows / 'System32'};{windows / 'SysWOW64'};Arm64Unused"
out = checkout / "out" / os.environ["ARGS"]
out.mkdir(exist_ok=True, parents=True)

for hive, name in ((winreg.HKEY_CURRENT_USER, "HKCU"), (winreg.HKEY_LOCAL_MACHINE, "HKLM")):
    try:
        with winreg.OpenKey(hive, r"Software\Microsoft\Command Processor") as key:
            winreg.QueryValueEx(key, "AutoRun")
        present = True
    except FileNotFoundError:
        present = False
    print(f"{prefix} {name} cmd AutoRun present={present}", flush=True)
print(f"{prefix} legacy vcvarsall={(vs / 'VC/vcvarsall.bat').is_file()}", flush=True)

instrumentation = r'''
def _JaalToolchainResult(label, code, data):
    output = data.decode(errors='ignore')
    paths = [line for line in output.splitlines() if line.upper().startswith('PATH=')]
    candidates = [
        any(os.path.isfile(os.path.join(part, 'cl.exe')) for part in path[5:].split(os.pathsep))
        for path in paths
    ]
    marker = '[jaal-toolchain-probe]'
    markers = [
        phrase for phrase in (
            '[ERROR:vcvarsall.bat]',
            '[ERROR:VsDevCmd.bat]',
            'The input line is too long',
            'The syntax of the command is incorrect',
            'was not found',
            'not recognized as an internal or external command',
            'Environment initialized',
        )
        if phrase.lower() in output.lower()
    ]
    print(f'{marker} {label}: exit={code} path_sizes={[len(p) - 5 for p in paths]} '
          f'cl_on_paths={candidates} markers={markers}', file=sys.stderr)
    return bool(candidates and candidates[-1])


def _JaalToolchainProbe(args, code, data):
    batch, arch = args[:2]
    print(f'[jaal-toolchain-probe] stock batch={batch} arch={arch} '
          f'parent_path_size={len(os.environ.get("PATH", ""))} '
          f'VSCMD_VER_set={bool(os.environ.get("VSCMD_VER"))}', file=sys.stderr)
    if _JaalToolchainResult('stock', code, data):
        return
    comspec = os.environ.get('ComSpec') or os.path.join(os.environ['SystemRoot'], 'System32', 'cmd.exe')
    for flags, verb in (('/d ', ''), ('', 'call '), ('/d ', 'call ')):
        line = subprocess.list2cmdline(args[:-2])
        cmd = f'"{comspec}" {flags}/c "{verb}{line} && set"'
        probe = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        _JaalToolchainResult(f'cmd {flags}{verb}'.strip(), probe.returncode, probe.stdout)
    modern = os.path.join(os.environ['vs2026_install'], 'VC', 'Auxiliary', 'Build', 'vcvarsall.bat')
    if os.path.normcase(batch) != os.path.normcase(modern):
        probe = subprocess.run([modern, *args[1:]], shell=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        _JaalToolchainResult('modern batch', probe.returncode, probe.stdout)
    env = dict(os.environ)
    env['PATH'] = os.pathsep.join((
        os.path.join(env['SystemRoot'], 'System32'), env['SystemRoot'],
        os.path.join(env['ProgramFiles(x86)'], 'Microsoft Visual Studio', 'Installer'),
        os.path.dirname(sys.executable), env['DEPOT_TOOLS'],
    ))
    probe = subprocess.run(args, shell=True, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    _JaalToolchainResult('short parent PATH', probe.returncode, probe.stdout)


'''
source = setup.read_text(encoding="utf-8")
hook = "    variables, _ = popen.communicate()\n"
if source.count(hook) != 1:
    sys.exit("Expected exactly one Chromium batch capture point")
source = source.replace("def _LoadEnvFromBat(args):", instrumentation + "def _LoadEnvFromBat(args):")
source = source.replace(hook, hook + "    _JaalToolchainProbe(args, popen.returncode, variables)\n")
compile(source, str(setup), "exec")
setup.write_text(source, encoding="utf-8")

for arch in ("x86", "x64"):
    proc = subprocess.run(
        [sys.executable, str(setup), str(vs), str(sdk), runtime, "win", arch, "none"],
        cwd=out, stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace",
    )
    for line in proc.stderr.splitlines():
        if line.startswith(prefix):
            print(line)
    print(f"{prefix} setup_toolchain.py {arch}: exit={proc.returncode}", flush=True)
