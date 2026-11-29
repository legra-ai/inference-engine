#!/usr/bin/env node
'use strict';
process.exitCode = require('./index.cjs').runCli(process.argv.slice(2));
