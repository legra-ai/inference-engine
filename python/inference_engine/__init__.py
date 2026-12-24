"""Native profile inspection and a shared Rust file-to-RDF command."""
import json
from . import _native

__version__ = _native.__version__

def profiles():
    """Return the exact available shared rule-profile selectors."""
    return _native.profiles()

def rule_sets():
    """Return every rule set that the command's --rules option accepts by name."""
    return _native.rule_sets()

def default_rule_sets():
    """Return the rule sets that the command runs without --rules."""
    return _native.default_rule_sets()

def compile_profile(selector):
    """Compile a shared profile into portable rules with explicit exclusions."""
    return json.loads(_native.compile_profile(selector))
