# Lo escribe ForJalAI. Lo carga Python al empezar, como `sitecustomize`: le quita los tropiezos
# que tiene encerrado (docs/ARCHITECTURE.md, decisión 147).
import os
import sys

# 1. Una carpeta «solo para el usuario», como las temporales, deja fuera al propio programa:
#    Windows pone los permisos de su dueño, y el encierro no es él.
_mkdir = os.mkdir


def mkdir(path, mode=0o777, *, dir_fd=None):
    return _mkdir(path, 0o777 if mode == 0o700 else mode)


os.mkdir = mkdir

# 2. Los paquetes del entorno del proyecto, y lo suyo si está instalado en modo editable.
_site = os.environ.get("FORJAL_SITE")
if _site:
    import site

    site.addsitedir(_site)
sys.path.extend(filter(None, os.environ.get("FORJAL_PATHS", "").split(os.pathsep)))
