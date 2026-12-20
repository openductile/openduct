# AWS Comprehend

Text analysis with [Amazon Comprehend](https://aws.amazon.com/comprehend/): a text's sentiment, the people, places
and other things it names, its key phrases, its language, the personal information in it and how toxic it is.

## Source

Written by hand from the Amazon Comprehend API Reference, read on 2026-12-19:
<https://docs.aws.amazon.com/comprehend/latest/APIReference/welcome.html> and its pages for DetectSentiment,
DetectEntities, DetectKeyPhrases, DetectDominantLanguage, DetectPiiEntities and DetectToxicContent; the service's
endpoints at <https://docs.aws.amazon.com/general/latest/gr/comprehend.html>; the AWS JSON 1.1 protocol at
<https://smithy.io/2.0/aws/protocols/aws-json-1_1-protocol.html>; and the service's published model in
<https://github.com/aws/api-models-aws>. Labels and descriptions are our own words.

## Signing in

An IAM user's or role's **access key ID** and **secret access key** (a **session token** too, for temporary
keys) and the **Region** to ask, such as `us-east-1`. The key needs `comprehend:DetectSentiment`,
`comprehend:DetectEntities`, `comprehend:DetectKeyPhrases`, `comprehend:DetectDominantLanguage`,
`comprehend:DetectPiiEntities` and `comprehend:DetectToxicContent`, or those of the actions you use. Every request
is signed with Signature Version 4.

Regions reached: us-east-1, us-east-2, us-west-2, ca-central-1, eu-west-1, eu-west-2, eu-central-1, ap-south-1,
ap-southeast-1, ap-southeast-2, ap-northeast-1 and ap-northeast-2.

## Actions

Each takes one `text` and, but for the language itself, its `language` code.

- **Detect sentiment** (`detect_sentiment`): `Sentiment` (POSITIVE, NEGATIVE, NEUTRAL or MIXED) and
  `SentimentScore`. At most 5 KB of text. The default action.
- **Detect entities** (`detect_entities`): each `Text`, `Type`, `Score` and where it is.
- **Detect key phrases** (`detect_key_phrases`).
- **Detect language** (`detect_language`): at least 20 characters.
- **Detect personal information** (`detect_pii_entities`): each `Type`, `Score` and where it is - not the text
  itself. English or Spanish.
- **Detect toxicity** (`detect_toxicity`): `Toxicity` from 0 to 1 and a score for each label. English only, at
  most 1 KB.

## Limits

- One text a step: the batch operations, analysis jobs, custom models and endpoints, documents as files, targeted
  sentiment and syntax are not done.
- AWS GovCloud and the FIPS and dual-stack endpoints are not reached.
- There is nothing for Check to ask without a text, so a credential is checked by its first use.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (answers from the reference's examples where it has them, else
shaped to its response syntax) and a refusal (400, an UnsupportedLanguageException; the shape is the protocol's,
the words an example), with made-up keys.

```sh
openduct app check apps/aws_comprehend --bar 80
openduct app test apps/aws_comprehend
```
