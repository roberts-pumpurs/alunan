//! An effect edit is advisory. Use the same parsed files and visibility,
//! then recheck the complete program without hints or persistent writes.
use crate::{
    compiler,
    data::{Signature, Span},
    effects::{Definitions, Effect},
    explicit::sources::Sources,
    resources,
    syntax::{self, Declaration, Parameter},
};

fn verify(sources: &Sources, defs: &Definitions, sig: &Signature, names: &mut Vec<String>) -> bool {
    let mut items = vec![];
    for (_, text, start) in sources.files() {
        if text
            .lines()
            .all(|l| l.split("//").next().unwrap().trim().is_empty())
        {
            continue;
        }
        let Ok(parsed) = syntax::parse_at(text, start) else {
            return false;
        };
        items.extend(
            parsed
                .into_iter()
                .filter(|d| !matches!(d, Declaration::Import { .. })),
        );
    }
    let Some(header) = items.iter_mut().find_map(|d| match d {
        Declaration::Function(f) if f.header.span == sig.span && f.header.name == sig.name => {
            Some(&mut f.header)
        }
        _ => None,
    }) else {
        return false;
    };

    for param in &header.params {
        if let Parameter::Callback {
            variable: Some(var),
            ..
        } = param
            && !names.contains(var)
        {
            names.push(var.clone());
        }
    }
    header.needs.clear();
    if !names.is_empty() {
        let text = format!("fn candidate() -> Unit needs {} {{}}", names.join(", "));
        let Ok(mut parsed) = syntax::parse(&text) else {
            return false;
        };
        let Some(Declaration::Function(f)) = parsed.pop() else {
            return false;
        };
        header.needs = f.header.needs;
    }
    compiler::compile_saved(items, defs.aliases.visibility.clone(), false, None).is_ok()
}

pub fn suggest(
    sources: &Sources,
    defs: &Definitions,
    sig: &Signature,
    required: &[(Effect, Span)],
) {
    let visibility = &defs.aliases.visibility;
    if sig.needs.is_empty()
        || visibility.toolchain(&sig.span)
        || sig.can_raise()
        || sig.name.contains(['.', '<'])
    {
        return;
    }
    let mut keep = vec![];
    let mut unused = vec![];
    for &decl in &sig.needs {
        let mut used = false;
        for &(mut effect, _) in required {
            if !resources::allowed(&[decl], effect) {
                continue;
            }
            if let Effect::File(_, ref mut scope) = effect
                && scope.grant.is_some_and(|g| g >= sig.file_parameters.len())
            {
                scope.grant = None;
            }
            if matches!(effect,Effect::Alloc(Some(i))|Effect::Free(Some(i)) if i>=sig.brands.len())
            {
                effect = decl;
            }
            if !keep.contains(&effect) {
                keep.push(effect);
            }
            used = true;
        }
        // Suspension and termination are checked after lowering.
        if !used && matches!(decl, Effect::Stall | Effect::Suspend) {
            keep.push(decl)
        } else if !used {
            unused.push(decl)
        }
    }
    if sig.needs.iter().all(|e| resources::allowed(&keep, *e)) {
        return;
    }
    let describe = |e: &Effect| resources::describe(defs, sig, *e);
    let mut names: Vec<_> = keep.iter().map(describe).collect();
    if !verify(sources, defs, sig, &mut names) {
        return;
    }
    let header = &sources.text[sig.span.clone()];
    let location =
        |s: &Span| visibility.location(s, 1 + sources.text[..s.start].matches('\n').count());
    let name = sig
        .name
        .strip_prefix("zzAlu")
        .and_then(|n| n.split_once('_'))
        .map_or(sig.name.as_str(), |(_, n)| n);
    let edit = if names.is_empty() {
        "remove the needs clause".to_owned()
    } else {
        format!("use needs {}", names.join(", "))
    };
    let clause = header
        .rsplit_once("needs")
        .map_or("", |(_, s)| s.split("forbids").next().unwrap().trim());
    let reason = required.first().map_or_else(String::new, |(_, site)| {
        format!(
            "\n  required by {} at {}",
            sources.text[site.clone()]
                .lines()
                .next()
                .unwrap_or("operation"),
            location(site)
        )
    });
    let unused = unused.iter().map(describe).collect::<Vec<_>>().join(", ");
    let unused = if unused.is_empty() {
        String::new()
    } else {
        format!("\n  unused {unused}")
    };
    let hint = format!(
        "hint: {name} at {} can {edit}\n  declared needs {clause}{reason}{unused}",
        location(&sig.span)
    );
    eprintln!("{}", crate::adr_0067_modules::readable(&hint));
}
