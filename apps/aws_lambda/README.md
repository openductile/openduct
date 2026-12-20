# AWS Lambda

Serverless functions in [AWS Lambda](https://aws.amazon.com/lambda/) - listed, looked up, run, made, changed and removed.

## Signing in

In the AWS Console, **IAM**: create an access key for a user or role with the Lambda permissions your workflows need
(`lambda:ListFunctions`, `lambda:GetFunction`, `lambda:InvokeFunction`, `lambda:UpdateFunctionConfiguration`,
`lambda:DeleteFunction`, `lambda:ListAliases`, `lambda:ListVersionsByFunction`, `lambda:PublishVersion`,
`lambda:ListEventSourceMappings`, `lambda:ListTags`, `lambda:TagResource`, `lambda:UntagResource`). Add the access
key ID, the secret access key and the region under Credentials as an AWS Lambda credential.

For temporary keys from an assumed role, also give the session token.

## Actions

- **List functions** (`list_functions`): every function in the account and region, with its runtime, memory and
  when it was last changed; every page.
- **Look up a function** (`get_function`): one function by its name or ARN, with its code location and tags.
- **A function's configuration** (`get_function_configuration`): runtime, handler, memory, timeout, environment
  and layers.
- **Run a function** (`invoke_function`): call a function with a JSON payload and get its answer. Waits up to
  300 seconds.
- **Run a function without waiting** (`invoke_async`): call a function without waiting for its answer.
- **Change a function's settings** (`update_function_configuration`): memory, timeout, environment, handler,
  description or runtime.
- **Delete a function** (`delete_function`): a function removed, by its name or ARN.
- **List a function's aliases** (`list_aliases`): every alias with the version it points to.
- **List a function's versions** (`list_versions`): every published version.
- **Publish a version** (`publish_version`): the current code and settings kept as a numbered version.
- **List event source mappings** (`list_event_source_mappings`): the event sources connected to a function.
- **List a function's tags** (`list_tags`): the tags on a function, by its ARN.
- **Tag a function** (`tag_function`): tags added to a function.
- **Remove tags from a function** (`untag_function`): tags removed by their keys.

## Tested

Not run against a live account; tested against recorded exchanges.
