#pragma once
#include "rust/cxx.h"
struct Recording;
int run_view(rust::Box<Recording> data, rust::Str source, bool smoke);
int run_project(rust::Box<Recording> data, rust::Str json, rust::Str source, bool smoke);
