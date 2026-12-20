# Running a cluster

Several brokers that keep each partition in more than one place, so one can be lost without losing a write. [Deployment](deployment.md) covers a single node and everything the two share.

## A cluster

Three brokers (or five) share the data: every partition is kept by three of them (`--replication-factor`) and led
by one, leaders spread over the brokers. Each broker is started with the whole list and its own id:

```sh
# The same secret on every broker, at least 16 characters, in a file only OpenDuct's user may read.
install -m 600 /dev/null /etc/openduct/cluster-secret && openssl rand -hex 32 > /etc/openduct/cluster-secret
openduct serve \
  --cluster-secret-file /etc/openduct/cluster-secret \
  --node-id 1 \
  --listen 0.0.0.0:9092 --advertise 10.0.1.11:9092 \
  --replication-listen 10.0.1.11:9093 \
  --data-dir /var/lib/openduct \
  --brokers 1=10.0.1.11:9093@10.0.1.11:9092,2=10.0.1.12:9093@10.0.1.12:9092,3=10.0.1.13:9093@10.0.1.13:9092
```

Each entry of `--brokers` is `id=replication-address@client-address`: where the other brokers reach it, and where
clients do (its `--advertise`). Clients may bootstrap from any broker; every broker's metadata names each
partition's leader, which takes its writes and reads, and the coordinator, which takes consumer groups. The secret
is read only from a file (`--cluster-secret-file`), never from the environment.

- **Writes** are acknowledged once most of a partition's brokers hold them on disk (two of three), whatever `acks`
  a producer asks for. A partition takes writes while most of its brokers are up; with fewer it waits, and loses
  nothing.
- **Losing a broker:** for each partition it led, the others elect a new leader within a few seconds
  (`NOT_LEADER_OR_FOLLOWER` meanwhile, which clients retry); the other partitions never stop. If it coordinated the
  consumer groups, they re-form on the new coordinator.
- **Starting a cluster:** the broker with the lowest id starts it the first time, so start that one too. Ids are
  for good: a broker keeps its id for life.
- **A broker back after a stop** catches up from the others. One back with an empty disk (a replaced volume)
  rejoins under its id - broker 1 too - and is rebuilt from the others' snapshots and logs; until it has caught up
  it does not vote, so it cannot help elect a leader missing what it had acknowledged.
- **A broker new to the cluster** - a founder started a little after the others, or one added later - starts with an
  empty disk too, but has nothing to rebuild: the cluster has no record of it, and its copies take part at once. The
  cluster records each broker before that broker holds a copy of anything, which is how a broker back with an empty
  disk is told from a new one (`openduct-raft` `empty_disk`).
- **Adding a broker:** start it like the others, with every broker in `--brokers` (itself included). It joins the
  cluster by itself; new topics use it at once. `openduct cluster rebalance --bootstrap <any broker>` then moves
  partitions onto it until every broker holds, and leads, about as many as the others.
- **Taking a broker out:** `openduct cluster remove-broker <id> --bootstrap <another broker>` moves its partitions
  to the others, waits for that, and takes it out of the cluster; then stop it. `openduct cluster status` shows
  each broker's share and the moves under way. Kafka's own `kafka-reassign-partitions.sh` works too.
- **Tiered storage:** `--tier-s3-bucket <bucket>` (with `--tier-s3-region`, and `--tier-s3-endpoint` for an
  S3-compatible store) keeps only the recent segments on the brokers' disks - `--tier-local-retention-mib` per
  partition, 1024 by default - and the rest in the bucket, read back when asked for. Give the brokers an IAM role
  that may get, put and delete objects under the prefix, or key files (`--tier-s3-access-key-file`,
  `--tier-s3-secret-key-file`); `--tier-s3-create-bucket` and `--tier-prefix` are there for a store of your own. See
  [storage](storage.md#tiered-storage---tier-s3-bucket).
- **Security:** TLS on the client port, sign-in and access rules are required beyond the loopback address; see
  [security](security.md).
- **Upgrades:** one broker at a time, clients running throughout; see [upgrades](upgrades.md).
- **Leaders go home:** after a broker comes back, each partition it led first is handed back to it once it has
  caught up, two minutes after it went (`--hand-back-after-secs`, 120), so the load spreads again by itself.
- **TLS between brokers:** give each broker a certificate signed by the cluster's own authority, naming the host of
  its replication address, and usable as both server and client (`--replication-tls-cert`, `--replication-tls-key`,
  `--replication-tls-ca`, or `OPENDUCT_REPLICATION_TLS_*`). Every connection between brokers is then TLS 1.3, and a
  broker accepts another only if the same authority signed its certificate. Without TLS everything between
  brokers, the secret too, travels as written: keep the replication port (`--replication-listen`, 9093 here) on a
  private network then. Clients' connections take TLS with `--tls-cert` ([security](security.md#tls-on-the-client-port)).

### The studio and workflows in a cluster

`openduct start` takes every setting above too: each node runs a broker and, beside it, the studio, and together
they are one OpenDuct. Put the nodes' studio ports (5480) behind one load balancer, and send webhooks to it as well:

```sh
openduct start \
  --cluster-secret-file /etc/openduct/cluster-secret \
  --node-id 1 \
  --listen 0.0.0.0:9092 --advertise 10.0.1.11:9092 \
  --replication-listen 10.0.1.11:9093 \
  --studio-listen 0.0.0.0:5480 --studio-host flows.example.com --studio-secure-cookies \
  --studio-url https://flows.example.com \
  --data-dir /var/lib/openduct \
  --brokers 1=10.0.1.11:9093@10.0.1.11:9092,2=10.0.1.12:9093@10.0.1.12:9092,3=10.0.1.13:9093@10.0.1.13:9092
```

- **The first account:** the studio listens for other machines here, so its first account needs the setup token.
  Every node writes the same one to its output at its start (`Setup token:`), made from the cluster secret; or
  give your own with `--studio-setup-token-file` ([the first account](security.md#the-first-account)).
- **One studio, any node:** accounts, workspaces, workflows, credentials, files and runs are kept in the cluster,
  so every node shows the same, and a person signed in on one node is signed in on all of them.
- **Keys:** the key that signs sessions and the one that seals credentials are the cluster's: kept in it, each
  sealed with a key derived from the cluster secret, and the same on every node. Give every node the same secret
  from the start: a node given another one says so and does not start. A node that ran on its own before brings its
  keys when it joins (its `studio/` key files), so the credentials it sealed still open.
- **Runs spread over the nodes:** each workflow is read by every node as one consumer group, so its events run on
  whichever node reads them, and a node lost hands its share to the others (once its session in the group runs out,
  30 seconds). An event is run at least once: a run cut short by a lost node runs again on another - from the step
  that was going, the steps that had ended taken from the run's journal ([a run cut short](studio/runs.md#a-run-cut-short-and-run-again)).
- **Schedules run once:** every node queues each scheduled time, to the same partition and naming the time; the
  one node reading that partition claims each time (commits past it) before it runs it, so each time runs once -
  also when that node is lost and another takes the partition over. A schedule goes on while any node is up. A
  time whose run was cut short by its node's loss goes on from its journal on the node that takes the partition
  over; one whose journal cannot be used is not run again.

## When a copy is lost

A broker checks every copy before it serves it. Its replication log holds nothing before the last snapshot, so a copy
can be rebuilt on its broker only from a snapshot on that disk. When there is none - a lost disk, a damaged
directory - the broker sets the copy aside whole under `<data-dir>/set-aside/` (kept; nothing removes it), takes the
partition up again empty, and is caught up from the partition's leader. Until it is level it votes for no one and
does not stand for election, so it can never help elect a leader that is missing what it once acknowledged. This
needs nobody: one broker's loss repairs itself from the others. The same holds for a broker's copy of the cluster's
own state.

A snapshot that is there but cannot be read (a failed read, or one written by a newer build) is never removed; the
copy does not start until it reads.

### When most copies are lost

With most copies of a partition lost, the ones left cannot elect a leader: the brokers being rebuilt do not vote.
That is deliberate, and it means the partition waits. Nothing is removed while it waits.

A person may decide that the copies which kept their log are to be taken as they are. Start **every** broker with

    openduct serve ... --accept-surviving-copies <name>

where `<name>` is any name for this recovery (a date will do; `OPENDUCT_ACCEPT_SURVIVING_COPIES` in the environment
is the same). The brokers being rebuilt then vote, a copy that kept its log leads, and the others are rebuilt from
it. A write that only the lost copies held is gone - that is what is being accepted.

The name holds for one recovery. Once every partition a broker holds has a leader and is level, the broker writes the
name into `<data-dir>/recoveries-done` and it does nothing from then on, so it may stay in your settings. A later loss
needs a new name: it is never settled by a switch somebody left on.

A partition the surviving broker was leading recovers without any of this: it still holds its term, needs nobody's
vote, and the emptied copies are caught up from it.

### When no copy is left

It can happen that every copy of a partition lost what could rebuild it. `--accept-surviving-copies` does nothing for
such a partition - there is no surviving copy to accept - and it waits. `openduct health --ready` on any broker says
how many of its copies are being rebuilt; the same number on every broker, never going down, is this case.

A person may decide that such a partition is to be started again empty. Have **every** broker running, then start
them all with

    openduct serve ... --start-empty-where-no-copy-survived <name>

(`OPENDUCT_START_EMPTY_WHERE_NO_COPY_SURVIVED` in the environment is the same.) It includes
`--accept-surviving-copies`: a partition with a copy that kept its log is led by that copy within moments and the
others are rebuilt from it, exactly as above, and nothing of it is lost. Only a partition that has had no leader for
thirty seconds is started again from nothing.

What you are accepting: everything such a partition held is gone. So is what a copy that kept its log, but could not
be reached during those thirty seconds, alone held - which is why every broker should be up first. What was on each
disk is not removed: it stays under `<data-dir>/set-aside/`.

The name holds for one recovery, as above.
