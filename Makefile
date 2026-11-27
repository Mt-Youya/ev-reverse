# Interpreter for the data scripts. `python` on PATH is the Microsoft Store stub
# on this host, so name a real one: an already-activated conda environment wins,
# otherwise this host's Anaconda base (where boto3/requests/bs4 live).
# Override per run: make refresh-courses PYTHON=C:/path/to/python.exe
PYTHON ?= $(or $(if $(CONDA_PREFIX),$(CONDA_PREFIX)/python.exe),D:/DevelopmentTools/Anaconda/python.exe)

.PHONY: build refresh-courses

build:
	cargo build --release -p evmedia-gui -p evmedia

refresh-courses:
	$(PYTHON) tools/courses_json.py
