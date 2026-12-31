// Desktop entry point for travelmate's mail template: a ucode template at TRM_TEMPLATE, variables in TRM_MAIL.
print(render(getenv('TRM_TEMPLATE'), json(getenv('TRM_MAIL'))));
