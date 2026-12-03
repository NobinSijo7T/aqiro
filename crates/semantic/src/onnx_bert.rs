use std::collections::HashMap;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SemanticError {
    #[error("failed reading semantic model file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid ONNX model format: {0}")]
    OnnxFormat(String),
    #[error("ONNX inference error: {0}")]
    Runtime(String),
}

#[derive(Debug, Clone)]
pub enum OnnxData {
    F32(Vec<f32>),
    I64(Vec<i64>),
    I32(Vec<i32>),
    U8(Vec<u8>),
    I8(Vec<i8>),
}

#[derive(Debug, Clone)]
pub struct OnnxTensor {
    pub dims: Vec<usize>,
    pub data: OnnxData,
}

impl OnnxTensor {
    pub fn f32(dims: Vec<usize>, v: Vec<f32>) -> Self {
        Self {
            dims,
            data: OnnxData::F32(v),
        }
    }

    pub fn i64(dims: Vec<usize>, v: Vec<i64>) -> Self {
        Self {
            dims,
            data: OnnxData::I64(v),
        }
    }

    pub fn numel(&self) -> usize {
        if self.dims.is_empty() {
            1
        } else {
            self.dims.iter().copied().product()
        }
    }

    pub fn as_f32(&self) -> Result<&[f32], SemanticError> {
        match &self.data {
            OnnxData::F32(v) => Ok(v),
            _ => Err(SemanticError::Runtime("expected f32 tensor".into())),
        }
    }

    pub fn as_i64(&self) -> Result<&[i64], SemanticError> {
        match &self.data {
            OnnxData::I64(v) => Ok(v),
            _ => Err(SemanticError::Runtime("expected i64 tensor".into())),
        }
    }
}

#[derive(Clone)]
struct PrepackedIntMat {
    k: usize,
    n: usize,
    b_shifted_t: Vec<i16>, // [N, K] contiguous along K
    col_sums: Vec<i32>,    // sum_k (b - b_zp) per column n
}

#[derive(Clone)]
enum OpNode {
    Constant {
        out: usize,
        tensor: OnnxTensor,
    },
    Shape {
        x: usize,
        out: usize,
    },
    Gather {
        data: usize,
        indices: usize,
        axis: i64,
        out: usize,
    },
    Slice {
        data: usize,
        starts: usize,
        ends: usize,
        axes: Option<usize>,
        steps: Option<usize>,
        out: usize,
    },
    Unsqueeze {
        x: usize,
        axes: Vec<i64>,
        out: usize,
    },
    Reshape {
        x: usize,
        shape: usize,
        out: usize,
    },
    Transpose {
        x: usize,
        perm: Vec<usize>,
        out: usize,
    },
    Concat {
        inputs: Vec<usize>,
        axis: i64,
        out: usize,
    },
    Cast {
        x: usize,
        to: i64,
        out: usize,
    },
    Add {
        a: usize,
        b: usize,
        out: usize,
    },
    Sub {
        a: usize,
        b: usize,
        out: usize,
    },
    Mul {
        a: usize,
        b: usize,
        out: usize,
    },
    Div {
        a: usize,
        b: usize,
        out: usize,
    },
    Pow {
        a: usize,
        b: usize,
        out: usize,
    },
    Sqrt {
        x: usize,
        out: usize,
    },
    Erf {
        x: usize,
        out: usize,
    },
    ReduceMean {
        x: usize,
        axes: Vec<i64>,
        keepdims: bool,
        out: usize,
    },
    Softmax {
        x: usize,
        axis: i64,
        out: usize,
    },
    MatMul {
        a: usize,
        b: usize,
        out: usize,
    },
    DynamicQuantizeLinear {
        x: usize,
        out_y: usize,
        out_scale: usize,
        out_zp: usize,
    },
    DequantizeLinear {
        x: usize,
        scale: usize,
        zp: Option<usize>,
        out: usize,
    },
    MatMulIntegerPrepacked {
        a: usize,
        a_zp: usize,
        mat: PrepackedIntMat,
        out: usize,
    },
    MatMulIntegerDynamic {
        a: usize,
        b: usize,
        a_zp: Option<usize>,
        b_zp: Option<usize>,
        out: usize,
    },
}

impl OpNode {
    fn input_slots(&self) -> Vec<usize> {
        match self {
            Self::Constant { .. } => Vec::new(),
            Self::Shape { x, .. }
            | Self::Unsqueeze { x, .. }
            | Self::Transpose { x, .. }
            | Self::Cast { x, .. }
            | Self::Sqrt { x, .. }
            | Self::Erf { x, .. }
            | Self::ReduceMean { x, .. }
            | Self::Softmax { x, .. }
            | Self::DynamicQuantizeLinear { x, .. } => vec![*x],
            Self::Gather { data, indices, .. } => vec![*data, *indices],
            Self::Slice {
                data,
                starts,
                ends,
                axes,
                steps,
                ..
            } => {
                let mut v = vec![*data, *starts, *ends];
                if let Some(a) = axes {
                    v.push(*a);
                }
                if let Some(s) = steps {
                    v.push(*s);
                }
                v
            }
            Self::Reshape { x, shape, .. } => vec![*x, *shape],
            Self::Concat { inputs, .. } => inputs.clone(),
            Self::Add { a, b, .. }
            | Self::Sub { a, b, .. }
            | Self::Mul { a, b, .. }
            | Self::Div { a, b, .. }
            | Self::Pow { a, b, .. }
            | Self::MatMul { a, b, .. } => vec![*a, *b],
            Self::DequantizeLinear { x, scale, zp, .. } => {
                let mut v = vec![*x, *scale];
                if let Some(z) = zp {
                    v.push(*z);
                }
                v
            }
            Self::MatMulIntegerPrepacked { a, a_zp, .. } => vec![*a, *a_zp],
            Self::MatMulIntegerDynamic {
                a, b, a_zp, b_zp, ..
            } => {
                let mut v = vec![*a, *b];
                if let Some(z) = a_zp {
                    v.push(*z);
                }
                if let Some(z) = b_zp {
                    v.push(*z);
                }
                v
            }
        }
    }
}

pub struct BertOnnxModel {
    slot_count: usize,
    input_ids_slot: usize,
    attention_mask_slot: usize,
    token_type_ids_slot: usize,
    output_slot: usize,
    initializers: Vec<Option<OnnxTensor>>,
    ops: Vec<OpNode>,
    slot_last_use: Vec<usize>,
}

impl BertOnnxModel {
    pub fn load(onnx_path: &Path) -> Result<Self, SemanticError> {
        let raw = fs::read(onnx_path).map_err(|source| SemanticError::Io {
            path: onnx_path.display().to_string(),
            source,
        })?;

        let mut graph_bytes: Option<&[u8]> = None;
        for (fn_, wt, val) in iter_pb(&raw)? {
            if fn_ == 7 && wt == 2 {
                graph_bytes = Some(val);
                break;
            }
        }
        let g = graph_bytes
            .ok_or_else(|| SemanticError::OnnxFormat("missing GraphProto in ONNX".into()))?;

        let mut name_to_slot: HashMap<String, usize> = HashMap::new();
        let mut get_or_alloc = |name: &str| -> usize {
            if name.is_empty() {
                return usize::MAX;
            }
            if let Some(&id) = name_to_slot.get(name) {
                id
            } else {
                let id = name_to_slot.len();
                name_to_slot.insert(name.to_string(), id);
                id
            }
        };

        let mut raw_nodes: Vec<&[u8]> = Vec::new();
        let mut init_map: HashMap<usize, OnnxTensor> = HashMap::new();
        let mut graph_inputs: Vec<String> = Vec::new();
        let mut graph_outputs: Vec<String> = Vec::new();

        for (fn_, wt, val) in iter_pb(g)? {
            match (fn_, wt) {
                (1, 2) => raw_nodes.push(val),
                (5, 2) => {
                    let (name, tensor) = parse_tensor_proto(val)?;
                    let slot = get_or_alloc(&name);
                    init_map.insert(slot, tensor);
                }
                (11, 2) => graph_inputs.push(parse_value_info_name(val)?),
                (12, 2) => graph_outputs.push(parse_value_info_name(val)?),
                _ => {}
            }
        }

        let input_ids_slot = get_or_alloc(
            graph_inputs
                .iter()
                .find(|s| s.contains("input_ids"))
                .map(String::as_str)
                .unwrap_or("input_ids"),
        );
        let attention_mask_slot = get_or_alloc(
            graph_inputs
                .iter()
                .find(|s| s.contains("attention_mask"))
                .map(String::as_str)
                .unwrap_or("attention_mask"),
        );
        let token_type_ids_slot = get_or_alloc(
            graph_inputs
                .iter()
                .find(|s| s.contains("token_type_ids"))
                .map(String::as_str)
                .unwrap_or("token_type_ids"),
        );
        let output_slot = get_or_alloc(
            graph_outputs
                .first()
                .map(String::as_str)
                .unwrap_or("last_hidden_state"),
        );

        let mut ops = Vec::with_capacity(raw_nodes.len());
        let mut consumed_weight_slots = Vec::new();

        for nbytes in raw_nodes {
            let mut ins: Vec<String> = Vec::new();
            let mut outs: Vec<String> = Vec::new();
            let mut op_type = String::new();
            let mut attrs_i: HashMap<String, i64> = HashMap::new();
            let mut attrs_is: HashMap<String, Vec<i64>> = HashMap::new();
            let mut attr_tensor: Option<OnnxTensor> = None;

            for (nfn, nwt, nval) in iter_pb(nbytes)? {
                match (nfn, nwt) {
                    (1, 2) => ins.push(String::from_utf8_lossy(nval).into_owned()),
                    (2, 2) => outs.push(String::from_utf8_lossy(nval).into_owned()),
                    (4, 2) => op_type = String::from_utf8_lossy(nval).into_owned(),
                    (5, 2) => {
                        let (aname, aval_i, aval_is, aval_t) = parse_attr_proto(nval)?;
                        if let Some(i) = aval_i {
                            attrs_i.insert(aname.clone(), i);
                        }
                        if !aval_is.is_empty() {
                            attrs_is.insert(aname.clone(), aval_is);
                        }
                        if let Some(t) = aval_t {
                            attr_tensor = Some(t);
                        }
                    }
                    _ => {}
                }
            }

            let in_slots: Vec<Option<usize>> = ins
                .iter()
                .map(|s| {
                    if s.is_empty() {
                        None
                    } else {
                        Some(get_or_alloc(s))
                    }
                })
                .collect();
            let out_slots: Vec<usize> = outs.iter().map(|s| get_or_alloc(s)).collect();

            let req_in = |idx: usize| -> Result<usize, SemanticError> {
                in_slots.get(idx).and_then(|o| *o).ok_or_else(|| {
                    SemanticError::OnnxFormat(format!("{op_type} missing input {idx}"))
                })
            };
            let req_out = |idx: usize| -> Result<usize, SemanticError> {
                out_slots.get(idx).copied().ok_or_else(|| {
                    SemanticError::OnnxFormat(format!("{op_type} missing out {idx}"))
                })
            };

            let node = match op_type.as_str() {
                "Constant" => OpNode::Constant {
                    out: req_out(0)?,
                    tensor: attr_tensor.ok_or_else(|| {
                        SemanticError::OnnxFormat("Constant missing tensor".into())
                    })?,
                },
                "Shape" => OpNode::Shape {
                    x: req_in(0)?,
                    out: req_out(0)?,
                },
                "Gather" => OpNode::Gather {
                    data: req_in(0)?,
                    indices: req_in(1)?,
                    axis: attrs_i.get("axis").copied().unwrap_or(0),
                    out: req_out(0)?,
                },
                "Slice" => OpNode::Slice {
                    data: req_in(0)?,
                    starts: req_in(1)?,
                    ends: req_in(2)?,
                    axes: in_slots.get(3).and_then(|o| *o),
                    steps: in_slots.get(4).and_then(|o| *o),
                    out: req_out(0)?,
                },
                "Unsqueeze" => OpNode::Unsqueeze {
                    x: req_in(0)?,
                    axes: attrs_is.remove("axes").unwrap_or_default(),
                    out: req_out(0)?,
                },
                "Reshape" => OpNode::Reshape {
                    x: req_in(0)?,
                    shape: req_in(1)?,
                    out: req_out(0)?,
                },
                "Transpose" => OpNode::Transpose {
                    x: req_in(0)?,
                    perm: attrs_is
                        .remove("perm")
                        .unwrap_or_default()
                        .into_iter()
                        .map(|d| d as usize)
                        .collect(),
                    out: req_out(0)?,
                },
                "Concat" => OpNode::Concat {
                    inputs: in_slots.iter().filter_map(|o| *o).collect(),
                    axis: attrs_i.get("axis").copied().unwrap_or(0),
                    out: req_out(0)?,
                },
                "Cast" => OpNode::Cast {
                    x: req_in(0)?,
                    to: attrs_i.get("to").copied().unwrap_or(1),
                    out: req_out(0)?,
                },
                "Add" => OpNode::Add {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "Sub" => OpNode::Sub {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "Mul" => OpNode::Mul {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "Div" => OpNode::Div {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "Pow" => OpNode::Pow {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "Sqrt" => OpNode::Sqrt {
                    x: req_in(0)?,
                    out: req_out(0)?,
                },
                "Erf" => OpNode::Erf {
                    x: req_in(0)?,
                    out: req_out(0)?,
                },
                "ReduceMean" => OpNode::ReduceMean {
                    x: req_in(0)?,
                    axes: attrs_is.remove("axes").unwrap_or_default(),
                    keepdims: attrs_i.get("keepdims").copied().unwrap_or(1) != 0,
                    out: req_out(0)?,
                },
                "Softmax" => OpNode::Softmax {
                    x: req_in(0)?,
                    axis: attrs_i.get("axis").copied().unwrap_or(-1),
                    out: req_out(0)?,
                },
                "MatMul" => OpNode::MatMul {
                    a: req_in(0)?,
                    b: req_in(1)?,
                    out: req_out(0)?,
                },
                "DynamicQuantizeLinear" => OpNode::DynamicQuantizeLinear {
                    x: req_in(0)?,
                    out_y: req_out(0)?,
                    out_scale: req_out(1)?,
                    out_zp: req_out(2)?,
                },
                "DequantizeLinear" => OpNode::DequantizeLinear {
                    x: req_in(0)?,
                    scale: req_in(1)?,
                    zp: in_slots.get(2).and_then(|o| *o),
                    out: req_out(0)?,
                },
                "MatMulInteger" => {
                    let a = req_in(0)?;
                    let b = req_in(1)?;
                    let a_zp = in_slots.get(2).and_then(|o| *o);
                    let b_zp = in_slots.get(3).and_then(|o| *o);

                    if let (Some(a_zp_slot), Some(b_t)) = (a_zp, init_map.get(&b))
                        && b_t.dims.len() == 2
                    {
                        let bz_tensor = b_zp.and_then(|s| init_map.get(&s));
                        if let Some(mat) = prepack_int_weight(b_t, bz_tensor)? {
                            consumed_weight_slots.push(b);
                            OpNode::MatMulIntegerPrepacked {
                                a,
                                a_zp: a_zp_slot,
                                mat,
                                out: req_out(0)?,
                            }
                        } else {
                            OpNode::MatMulIntegerDynamic {
                                a,
                                b,
                                a_zp,
                                b_zp,
                                out: req_out(0)?,
                            }
                        }
                    } else {
                        OpNode::MatMulIntegerDynamic {
                            a,
                            b,
                            a_zp,
                            b_zp,
                            out: req_out(0)?,
                        }
                    }
                }
                other => {
                    return Err(SemanticError::OnnxFormat(format!(
                        "unsupported ONNX op '{other}'"
                    )));
                }
            };
            ops.push(node);
        }

        // Remove raw B weights that were already prepacked into contiguous [N, K] buffers.
        for slot in consumed_weight_slots {
            init_map.remove(&slot);
        }

        let slot_count = name_to_slot.len();
        let mut initializers = vec![None; slot_count];
        for (slot, tensor) in init_map {
            if slot < slot_count {
                initializers[slot] = Some(tensor);
            }
        }
        let mut slot_last_use = vec![usize::MAX; slot_count];
        for (op_idx, op) in ops.iter().enumerate() {
            for id in op.input_slots() {
                if id < slot_last_use.len() {
                    slot_last_use[id] = op_idx;
                }
            }
        }

        Ok(Self {
            slot_count,
            input_ids_slot,
            attention_mask_slot,
            token_type_ids_slot,
            output_slot,
            initializers,
            ops,
            slot_last_use,
        })
    }

    pub fn embed_single(
        &self,
        input_ids: &[i64],
        attention_mask: &[i64],
        token_type_ids: &[i64],
    ) -> Result<Vec<f32>, SemanticError> {
        let seq_len = input_ids.len();
        if seq_len == 0 {
            return Err(SemanticError::Runtime("empty token sequence".into()));
        }
        let mut slots: Vec<Option<OnnxTensor>> = vec![None; self.slot_count];
        slots[self.input_ids_slot] = Some(OnnxTensor::i64(vec![1, seq_len], input_ids.to_vec()));
        slots[self.attention_mask_slot] =
            Some(OnnxTensor::i64(vec![1, seq_len], attention_mask.to_vec()));
        slots[self.token_type_ids_slot] =
            Some(OnnxTensor::i64(vec![1, seq_len], token_type_ids.to_vec()));

        for (op_idx, op) in self.ops.iter().enumerate() {
            match op {
                OpNode::Constant { out, tensor } => {
                    slots[*out] = Some(tensor.clone());
                }
                OpNode::Shape { x, out } => {
                    let t = get_slot(&slots, &self.initializers, *x)?;
                    let dims = t.dims.iter().map(|&d| d as i64).collect::<Vec<_>>();
                    slots[*out] = Some(OnnxTensor::i64(vec![dims.len()], dims));
                }
                OpNode::Gather {
                    data,
                    indices,
                    axis,
                    out,
                } => {
                    slots[*out] = Some(op_gather(
                        get_slot(&slots, &self.initializers, *data)?,
                        get_slot(&slots, &self.initializers, *indices)?,
                        *axis,
                    )?);
                }
                OpNode::Slice {
                    data,
                    starts,
                    ends,
                    axes,
                    steps,
                    out,
                } => {
                    let axes_t = axes
                        .map(|s| get_slot(&slots, &self.initializers, s))
                        .transpose()?;
                    let steps_t = steps
                        .map(|s| get_slot(&slots, &self.initializers, s))
                        .transpose()?;
                    slots[*out] = Some(op_slice(
                        get_slot(&slots, &self.initializers, *data)?,
                        get_slot(&slots, &self.initializers, *starts)?,
                        get_slot(&slots, &self.initializers, *ends)?,
                        axes_t,
                        steps_t,
                    )?);
                }
                OpNode::Unsqueeze { x, axes, out } => {
                    slots[*out] = Some(op_unsqueeze(
                        get_slot(&slots, &self.initializers, *x)?,
                        axes,
                    )?);
                }
                OpNode::Reshape { x, shape, out } => {
                    slots[*out] = Some(op_reshape(
                        get_slot(&slots, &self.initializers, *x)?,
                        get_slot(&slots, &self.initializers, *shape)?,
                    )?);
                }
                OpNode::Transpose { x, perm, out } => {
                    slots[*out] = Some(op_transpose(
                        get_slot(&slots, &self.initializers, *x)?,
                        perm,
                    )?);
                }
                OpNode::Concat { inputs, axis, out } => {
                    let mut list = Vec::with_capacity(inputs.len());
                    for &s in inputs {
                        list.push(get_slot(&slots, &self.initializers, s)?);
                    }
                    slots[*out] = Some(op_concat(&list, *axis)?);
                }
                OpNode::Cast { x, to, out } => {
                    slots[*out] = Some(op_cast(get_slot(&slots, &self.initializers, *x)?, *to)?);
                }
                OpNode::Add { a, b, out } => {
                    slots[*out] = Some(op_binary(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        BinOp::Add,
                    )?);
                }
                OpNode::Sub { a, b, out } => {
                    slots[*out] = Some(op_binary(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        BinOp::Sub,
                    )?);
                }
                OpNode::Mul { a, b, out } => {
                    slots[*out] = Some(op_binary(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        BinOp::Mul,
                    )?);
                }
                OpNode::Div { a, b, out } => {
                    slots[*out] = Some(op_binary(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        BinOp::Div,
                    )?);
                }
                OpNode::Pow { a, b, out } => {
                    slots[*out] = Some(op_binary(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        BinOp::Pow,
                    )?);
                }
                OpNode::Sqrt { x, out } => {
                    let t = get_slot(&slots, &self.initializers, *x)?;
                    let v = t.as_f32()?.iter().map(|&z| z.sqrt()).collect();
                    slots[*out] = Some(OnnxTensor::f32(t.dims.clone(), v));
                }
                OpNode::Erf { x, out } => {
                    let t = get_slot(&slots, &self.initializers, *x)?;
                    let v = t.as_f32()?.iter().map(|&z| fast_erf_f32(z)).collect();
                    slots[*out] = Some(OnnxTensor::f32(t.dims.clone(), v));
                }
                OpNode::ReduceMean {
                    x,
                    axes,
                    keepdims,
                    out,
                } => {
                    slots[*out] = Some(op_reduce_mean(
                        get_slot(&slots, &self.initializers, *x)?,
                        axes,
                        *keepdims,
                    )?);
                }
                OpNode::Softmax { x, axis, out } => {
                    slots[*out] = Some(op_softmax(
                        get_slot(&slots, &self.initializers, *x)?,
                        *axis,
                    )?);
                }
                OpNode::MatMul { a, b, out } => {
                    slots[*out] = Some(op_matmul(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                    )?);
                }
                OpNode::DynamicQuantizeLinear {
                    x,
                    out_y,
                    out_scale,
                    out_zp,
                } => {
                    let (y, s, z) =
                        op_dynamic_quantize_linear(get_slot(&slots, &self.initializers, *x)?)?;
                    slots[*out_y] = Some(y);
                    slots[*out_scale] = Some(s);
                    slots[*out_zp] = Some(z);
                }
                OpNode::DequantizeLinear { x, scale, zp, out } => {
                    let zp_t = zp
                        .map(|s| get_slot(&slots, &self.initializers, s))
                        .transpose()?;
                    slots[*out] = Some(op_dequantize_linear(
                        get_slot(&slots, &self.initializers, *x)?,
                        get_slot(&slots, &self.initializers, *scale)?,
                        zp_t,
                    )?);
                }
                OpNode::MatMulIntegerPrepacked { a, a_zp, mat, out } => {
                    slots[*out] = Some(op_matmul_int_prepacked(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *a_zp)?,
                        mat,
                    )?);
                }
                OpNode::MatMulIntegerDynamic {
                    a,
                    b,
                    a_zp,
                    b_zp,
                    out,
                } => {
                    let az = a_zp
                        .map(|s| get_slot(&slots, &self.initializers, s))
                        .transpose()?;
                    let bz = b_zp
                        .map(|s| get_slot(&slots, &self.initializers, s))
                        .transpose()?;
                    slots[*out] = Some(op_matmul_int_dynamic(
                        get_slot(&slots, &self.initializers, *a)?,
                        get_slot(&slots, &self.initializers, *b)?,
                        az,
                        bz,
                    )?);
                }
            }

            // Free transient activation slots immediately after their last consumer.
            for id in op.input_slots() {
                if id != self.output_slot && self.slot_last_use.get(id).copied() == Some(op_idx) {
                    slots[id] = None;
                }
            }
        }

        let hidden = slots[self.output_slot]
            .take()
            .ok_or_else(|| SemanticError::Runtime("missing last_hidden_state output".into()))?;
        let hd = hidden.as_f32()?;
        let dim = *hidden.dims.last().unwrap_or(&384);
        if hidden.dims.len() != 3 || hd.len() < seq_len * dim {
            return Err(SemanticError::Runtime(format!(
                "unexpected last_hidden_state shape {:?}",
                hidden.dims
            )));
        }

        // Attention-masked mean pooling + L2 normalization
        let mut pooled = vec![0.0f32; dim];
        let mut mask_sum = 0.0f32;
        for (tok_idx, &m) in attention_mask.iter().enumerate() {
            if m != 0 {
                let row = &hd[tok_idx * dim..(tok_idx + 1) * dim];
                for (p, &v) in pooled.iter_mut().zip(row.iter()) {
                    *p += v;
                }
                mask_sum += 1.0;
            }
        }
        let inv = 1.0 / mask_sum.max(1e-9);
        let mut norm_sq = 0.0f32;
        for p in &mut pooled {
            *p *= inv;
            norm_sq += (*p) * (*p);
        }
        let inv_norm = 1.0 / norm_sq.sqrt().max(1e-12);
        for p in &mut pooled {
            *p *= inv_norm;
        }
        Ok(pooled)
    }
}

fn get_slot<'a>(
    slots: &'a [Option<OnnxTensor>],
    initializers: &'a [Option<OnnxTensor>],
    id: usize,
) -> Result<&'a OnnxTensor, SemanticError> {
    slots
        .get(id)
        .and_then(|s| s.as_ref())
        .or_else(|| initializers.get(id).and_then(|s| s.as_ref()))
        .ok_or_else(|| SemanticError::Runtime(format!("uninitialized ONNX slot {id}")))
}

fn prepack_int_weight(
    b: &OnnxTensor,
    b_zp: Option<&OnnxTensor>,
) -> Result<Option<PrepackedIntMat>, SemanticError> {
    let (k, n) = (b.dims[0], b.dims[1]);
    let bz_vals: Vec<i32> = match b_zp.map(|z| &z.data) {
        Some(OnnxData::I8(v)) => v.iter().map(|&x| i32::from(x)).collect(),
        Some(OnnxData::U8(v)) => v.iter().map(|&x| i32::from(x)).collect(),
        None => vec![0],
        _ => return Ok(None),
    };
    let mut b_shifted_t = vec![0i16; n * k];
    let mut col_sums = vec![0i32; n];

    match &b.data {
        OnnxData::I8(bd) => {
            for col in 0..n {
                let zp = *bz_vals.get(col).or_else(|| bz_vals.first()).unwrap_or(&0);
                let mut sum = 0i32;
                let dst = &mut b_shifted_t[col * k..(col + 1) * k];
                for row in 0..k {
                    let v = i32::from(bd[row * n + col]) - zp;
                    dst[row] = v as i16;
                    sum += v;
                }
                col_sums[col] = sum;
            }
        }
        OnnxData::U8(bd) => {
            for col in 0..n {
                let zp = *bz_vals.get(col).or_else(|| bz_vals.first()).unwrap_or(&0);
                let mut sum = 0i32;
                let dst = &mut b_shifted_t[col * k..(col + 1) * k];
                for row in 0..k {
                    let v = i32::from(bd[row * n + col]) - zp;
                    dst[row] = v as i16;
                    sum += v;
                }
                col_sums[col] = sum;
            }
        }
        _ => return Ok(None),
    }

    Ok(Some(PrepackedIntMat {
        k,
        n,
        b_shifted_t,
        col_sums,
    }))
}

fn op_matmul_int_prepacked(
    a: &OnnxTensor,
    a_zp: &OnnxTensor,
    mat: &PrepackedIntMat,
) -> Result<OnnxTensor, SemanticError> {
    let OnnxData::U8(ad) = &a.data else {
        return Err(SemanticError::Runtime(
            "expected u8 lhs for MatMulInteger".into(),
        ));
    };
    let az = match &a_zp.data {
        OnnxData::U8(v) => i32::from(*v.first().unwrap_or(&0)),
        OnnxData::I8(v) => i32::from(*v.first().unwrap_or(&0)),
        _ => 0,
    };
    let rank = a.dims.len();
    let k = mat.k;
    let n = mat.n;
    let m_rows = ad.len() / k.max(1);
    let mut out_dims = a.dims[..rank - 1].to_vec();
    out_dims.push(n);
    let mut out = vec![0i32; m_rows * n];

    for row in 0..m_rows {
        let a_row = &ad[row * k..(row + 1) * k];
        let o_row = &mut out[row * n..(row + 1) * n];
        for col in 0..n {
            let b_row = &mat.b_shifted_t[col * k..(col + 1) * k];
            let mut acc = 0i32;
            for kk in 0..k {
                acc += i32::from(a_row[kk]) * i32::from(b_row[kk]);
            }
            o_row[col] = acc - az * mat.col_sums[col];
        }
    }

    Ok(OnnxTensor {
        dims: out_dims,
        data: OnnxData::I32(out),
    })
}

fn op_matmul_int_dynamic(
    a: &OnnxTensor,
    b: &OnnxTensor,
    a_zp: Option<&OnnxTensor>,
    b_zp: Option<&OnnxTensor>,
) -> Result<OnnxTensor, SemanticError> {
    let (ar, br) = (a.dims.len(), b.dims.len());
    let (m, k, n) = (a.dims[ar - 2], a.dims[ar - 1], b.dims[br - 1]);
    let az = match a_zp.map(|z| &z.data) {
        Some(OnnxData::U8(v)) => i32::from(*v.first().unwrap_or(&0)),
        Some(OnnxData::I8(v)) => i32::from(*v.first().unwrap_or(&0)),
        _ => 0,
    };
    let bz = match b_zp.map(|z| &z.data) {
        Some(OnnxData::U8(v)) => i32::from(*v.first().unwrap_or(&0)),
        Some(OnnxData::I8(v)) => i32::from(*v.first().unwrap_or(&0)),
        _ => 0,
    };
    let a_vals: Vec<i32> = match &a.data {
        OnnxData::U8(v) => v.iter().map(|&x| i32::from(x) - az).collect(),
        OnnxData::I8(v) => v.iter().map(|&x| i32::from(x) - az).collect(),
        _ => {
            return Err(SemanticError::Runtime(
                "invalid a dtype for MatMulInt".into(),
            ));
        }
    };
    let b_vals: Vec<i32> = match &b.data {
        OnnxData::U8(v) => v.iter().map(|&x| i32::from(x) - bz).collect(),
        OnnxData::I8(v) => v.iter().map(|&x| i32::from(x) - bz).collect(),
        _ => {
            return Err(SemanticError::Runtime(
                "invalid b dtype for MatMulInt".into(),
            ));
        }
    };
    let batch_total: usize = a.dims[..ar - 2].iter().copied().product::<usize>().max(1);
    let mut out_dims = a.dims[..ar - 2].to_vec();
    out_dims.push(m);
    out_dims.push(n);
    let mut out = vec![0i32; batch_total * m * n];
    for batch in 0..batch_total {
        let a_off = if a_vals.len() > m * k {
            batch * m * k
        } else {
            0
        };
        let b_off = if b_vals.len() > k * n {
            batch * k * n
        } else {
            0
        };
        let o_off = batch * m * n;
        for i in 0..m {
            for j in 0..n {
                let mut acc = 0i32;
                for kk in 0..k {
                    acc += a_vals[a_off + i * k + kk] * b_vals[b_off + kk * n + j];
                }
                out[o_off + i * n + j] = acc;
            }
        }
    }
    Ok(OnnxTensor {
        dims: out_dims,
        data: OnnxData::I32(out),
    })
}

fn op_dynamic_quantize_linear(
    x: &OnnxTensor,
) -> Result<(OnnxTensor, OnnxTensor, OnnxTensor), SemanticError> {
    let xd = x.as_f32()?;
    let mut min_v = 0.0f32;
    let mut max_v = 0.0f32;
    for &v in xd {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    let scale = if (max_v - min_v).abs() < 1e-12 {
        1.0f32
    } else {
        (max_v - min_v) / 255.0
    };
    let zp = (-min_v / scale).round_ties_even().clamp(0.0, 255.0) as u8;
    let zp_f = f32::from(zp);
    let inv_scale = 1.0 / scale;
    let q: Vec<u8> = xd
        .iter()
        .map(|&v| (v * inv_scale + zp_f).round_ties_even().clamp(0.0, 255.0) as u8)
        .collect();
    Ok((
        OnnxTensor {
            dims: x.dims.clone(),
            data: OnnxData::U8(q),
        },
        OnnxTensor::f32(vec![], vec![scale]),
        OnnxTensor {
            dims: vec![],
            data: OnnxData::U8(vec![zp]),
        },
    ))
}

fn op_dequantize_linear(
    x: &OnnxTensor,
    scale: &OnnxTensor,
    zp: Option<&OnnxTensor>,
) -> Result<OnnxTensor, SemanticError> {
    let sd = scale.as_f32()?;
    let s = *sd.first().unwrap_or(&1.0);
    let zv: f32 = match zp.map(|z| &z.data) {
        Some(OnnxData::U8(v)) => f32::from(*v.first().unwrap_or(&0)),
        Some(OnnxData::I8(v)) => f32::from(*v.first().unwrap_or(&0)),
        Some(OnnxData::I32(v)) => *v.first().unwrap_or(&0) as f32,
        _ => 0.0,
    };
    let out = match &x.data {
        OnnxData::U8(v) => v.iter().map(|&d| (f32::from(d) - zv) * s).collect(),
        OnnxData::I8(v) => v.iter().map(|&d| (f32::from(d) - zv) * s).collect(),
        OnnxData::I32(v) => v.iter().map(|&d| (d as f32 - zv) * s).collect(),
        OnnxData::F32(v) => v.clone(),
        OnnxData::I64(v) => v.iter().map(|&d| d as f32).collect(),
    };
    Ok(OnnxTensor::f32(x.dims.clone(), out))
}

fn op_gather(
    data: &OnnxTensor,
    indices: &OnnxTensor,
    axis_raw: i64,
) -> Result<OnnxTensor, SemanticError> {
    let ax = if axis_raw < 0 {
        (data.dims.len() as i64 + axis_raw) as usize
    } else {
        axis_raw as usize
    };
    let idx_list: Vec<usize> = indices
        .as_i64()?
        .iter()
        .map(|&i| {
            if i < 0 {
                (data.dims[ax] as i64 + i) as usize
            } else {
                i as usize
            }
        })
        .collect();

    if ax == 0 {
        let mut out_dims = indices.dims.clone();
        out_dims.extend_from_slice(&data.dims[1..]);
        let row_len: usize = data.dims[1..].iter().copied().product::<usize>().max(1);
        match &data.data {
            OnnxData::F32(v) => {
                let mut out = Vec::with_capacity(idx_list.len() * row_len);
                for &i in &idx_list {
                    out.extend_from_slice(&v[i * row_len..(i + 1) * row_len]);
                }
                Ok(OnnxTensor::f32(out_dims, out))
            }
            OnnxData::U8(v) => {
                let mut out = Vec::with_capacity(idx_list.len() * row_len);
                for &i in &idx_list {
                    out.extend_from_slice(&v[i * row_len..(i + 1) * row_len]);
                }
                Ok(OnnxTensor {
                    dims: out_dims,
                    data: OnnxData::U8(out),
                })
            }
            OnnxData::I64(v) => {
                let mut out = Vec::with_capacity(idx_list.len() * row_len);
                for &i in &idx_list {
                    out.extend_from_slice(&v[i * row_len..(i + 1) * row_len]);
                }
                Ok(OnnxTensor::i64(out_dims, out))
            }
            _ => Err(SemanticError::Runtime("unsupported Gather dtype".into())),
        }
    } else {
        Err(SemanticError::Runtime(format!(
            "Gather only handles axis 0 cleanly, got axis {ax}"
        )))
    }
}

fn op_slice(
    data: &OnnxTensor,
    starts: &OnnxTensor,
    ends: &OnnxTensor,
    axes: Option<&OnnxTensor>,
    steps: Option<&OnnxTensor>,
) -> Result<OnnxTensor, SemanticError> {
    let rank = data.dims.len();
    let st = starts.as_i64()?;
    let en = ends.as_i64()?;
    let ax_list: Vec<usize> = match axes {
        Some(a) => a
            .as_i64()?
            .iter()
            .map(|&v| {
                if v < 0 {
                    (rank as i64 + v) as usize
                } else {
                    v as usize
                }
            })
            .collect(),
        None => (0..st.len()).collect(),
    };
    let sp_list: Vec<i64> = match steps {
        Some(s) => s.as_i64()?.to_vec(),
        None => vec![1; st.len()],
    };
    let mut begin = vec![0usize; rank];
    let mut finish = data.dims.clone();
    for (idx, &ax) in ax_list.iter().enumerate() {
        let dim = data.dims[ax] as i64;
        let _ = sp_list[idx];
        let mut s = st[idx];
        let mut e = en[idx];
        if s < 0 {
            s += dim;
        }
        if e < 0 {
            e += dim;
        }
        begin[ax] = s.clamp(0, dim) as usize;
        finish[ax] = e.clamp(0, dim) as usize;
    }
    let out_dims: Vec<usize> = begin
        .iter()
        .zip(finish.iter())
        .map(|(&s, &e)| e.saturating_sub(s))
        .collect();
    let in_strides = row_major_strides(&data.dims);
    let total = out_dims.iter().copied().product::<usize>().max(1);
    let mut coords = vec![0usize; rank];

    let OnnxData::I64(xd) = &data.data else {
        return Err(SemanticError::Runtime(
            "Slice currently supports i64".into(),
        ));
    };
    let mut out = Vec::with_capacity(total);
    for _ in 0..total {
        let mut src = 0usize;
        for a in 0..rank {
            src += (begin[a] + coords[a]) * in_strides[a];
        }
        out.push(xd[src]);
        for a in (0..rank).rev() {
            coords[a] += 1;
            if coords[a] < out_dims[a] {
                break;
            }
            coords[a] = 0;
        }
    }
    Ok(OnnxTensor::i64(out_dims, out))
}

fn op_unsqueeze(x: &OnnxTensor, axes: &[i64]) -> Result<OnnxTensor, SemanticError> {
    let new_rank = x.dims.len() + axes.len();
    let norm: Vec<usize> = axes
        .iter()
        .map(|&a| {
            if a < 0 {
                (new_rank as i64 + a) as usize
            } else {
                a as usize
            }
        })
        .collect();
    let mut dims = Vec::with_capacity(new_rank);
    let mut src_i = 0usize;
    for dst_i in 0..new_rank {
        if norm.contains(&dst_i) {
            dims.push(1);
        } else {
            dims.push(x.dims[src_i]);
            src_i += 1;
        }
    }
    Ok(OnnxTensor {
        dims,
        data: x.data.clone(),
    })
}

fn op_reshape(x: &OnnxTensor, shape: &OnnxTensor) -> Result<OnnxTensor, SemanticError> {
    let spec = shape.as_i64()?;
    let total = x.numel();
    let mut new_dims = Vec::with_capacity(spec.len());
    let mut neg_idx = None;
    let mut known = 1usize;
    for (i, &d) in spec.iter().enumerate() {
        if d == 0 {
            let kept = x.dims[i];
            new_dims.push(kept);
            known *= kept;
        } else if d < 0 {
            neg_idx = Some(i);
            new_dims.push(0);
        } else {
            let du = d as usize;
            new_dims.push(du);
            known *= du;
        }
    }
    if let Some(idx) = neg_idx {
        new_dims[idx] = total / known.max(1);
    }
    Ok(OnnxTensor {
        dims: new_dims,
        data: x.data.clone(),
    })
}

fn op_transpose(x: &OnnxTensor, perm: &[usize]) -> Result<OnnxTensor, SemanticError> {
    let xd = x.as_f32()?;
    let rank = x.dims.len();
    let out_dims: Vec<usize> = perm.iter().map(|&p| x.dims[p]).collect();
    let in_strides = row_major_strides(&x.dims);
    let total = xd.len();
    let mut out = Vec::with_capacity(total);
    let mut coords = vec![0usize; rank];
    for _ in 0..total {
        let mut src = 0usize;
        for (out_ax, &in_ax) in perm.iter().enumerate() {
            src += coords[out_ax] * in_strides[in_ax];
        }
        out.push(xd[src]);
        for ax in (0..rank).rev() {
            coords[ax] += 1;
            if coords[ax] < out_dims[ax] {
                break;
            }
            coords[ax] = 0;
        }
    }
    Ok(OnnxTensor::f32(out_dims, out))
}

fn op_concat(inputs: &[&OnnxTensor], axis_raw: i64) -> Result<OnnxTensor, SemanticError> {
    let rank = inputs[0].dims.len();
    let ax = if axis_raw < 0 {
        (rank as i64 + axis_raw) as usize
    } else {
        axis_raw as usize
    };
    let mut out_dims = inputs[0].dims.clone();
    out_dims[ax] = inputs.iter().map(|t| t.dims[ax]).sum();
    let outer: usize = out_dims[..ax].iter().copied().product::<usize>().max(1);
    let inner: usize = out_dims[ax + 1..].iter().copied().product::<usize>().max(1);
    let mut out = Vec::with_capacity(outer * out_dims[ax] * inner);
    for o in 0..outer {
        for t in inputs {
            let td = t.as_i64()?;
            let chunk = t.dims[ax] * inner;
            out.extend_from_slice(&td[o * chunk..(o + 1) * chunk]);
        }
    }
    Ok(OnnxTensor::i64(out_dims, out))
}

fn op_cast(x: &OnnxTensor, to: i64) -> Result<OnnxTensor, SemanticError> {
    if to == 1 {
        let f = match &x.data {
            OnnxData::F32(v) => v.clone(),
            OnnxData::I64(v) => v.iter().map(|&d| d as f32).collect(),
            OnnxData::I32(v) => v.iter().map(|&d| d as f32).collect(),
            OnnxData::U8(v) => v.iter().map(|&d| f32::from(d)).collect(),
            OnnxData::I8(v) => v.iter().map(|&d| f32::from(d)).collect(),
        };
        Ok(OnnxTensor::f32(x.dims.clone(), f))
    } else if to == 7 {
        let i = match &x.data {
            OnnxData::I64(v) => v.clone(),
            OnnxData::I32(v) => v.iter().map(|&d| i64::from(d)).collect(),
            OnnxData::F32(v) => v.iter().map(|&d| d as i64).collect(),
            OnnxData::U8(v) => v.iter().map(|&d| i64::from(d)).collect(),
            OnnxData::I8(v) => v.iter().map(|&d| i64::from(d)).collect(),
        };
        Ok(OnnxTensor::i64(x.dims.clone(), i))
    } else {
        Err(SemanticError::Runtime(format!(
            "unsupported Cast target {to}"
        )))
    }
}

#[derive(Copy, Clone)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

impl BinOp {
    fn eval_f32(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
            Self::Pow => a.powf(b),
        }
    }
}

fn op_binary(a: &OnnxTensor, b: &OnnxTensor, op: BinOp) -> Result<OnnxTensor, SemanticError> {
    let ad = a.as_f32()?;
    let bd = b.as_f32()?;

    if a.dims == b.dims {
        let out = ad
            .iter()
            .zip(bd.iter())
            .map(|(&x, &y)| op.eval_f32(x, y))
            .collect();
        return Ok(OnnxTensor::f32(a.dims.clone(), out));
    }
    if bd.len() == 1 {
        let bv = bd[0];
        let out = ad.iter().map(|&x| op.eval_f32(x, bv)).collect();
        return Ok(OnnxTensor::f32(a.dims.clone(), out));
    }
    if ad.len() == 1 {
        let av = ad[0];
        let out = bd.iter().map(|&y| op.eval_f32(av, y)).collect();
        return Ok(OnnxTensor::f32(b.dims.clone(), out));
    }

    let rank = a.dims.len().max(b.dims.len());
    let mut out_dims = vec![1usize; rank];
    let mut a_pad = vec![1usize; rank];
    let mut b_pad = vec![1usize; rank];
    for (i, &d) in a.dims.iter().rev().enumerate() {
        a_pad[rank - 1 - i] = d;
    }
    for (i, &d) in b.dims.iter().rev().enumerate() {
        b_pad[rank - 1 - i] = d;
    }
    for i in 0..rank {
        if a_pad[i] == b_pad[i] || a_pad[i] == 1 {
            out_dims[i] = b_pad[i];
        } else if b_pad[i] == 1 {
            out_dims[i] = a_pad[i];
        } else {
            return Err(SemanticError::Runtime(format!(
                "incompatible ONNX broadcast shapes {:?} and {:?}",
                a.dims, b.dims
            )));
        }
    }
    let a_st = broadcast_strides(&a_pad);
    let b_st = broadcast_strides(&b_pad);
    let total = out_dims.iter().copied().product::<usize>().max(1);
    let mut out = Vec::with_capacity(total);
    let mut coords = vec![0usize; rank];
    for _ in 0..total {
        let mut ia = 0usize;
        let mut ib = 0usize;
        for ax in 0..rank {
            ia += coords[ax] * a_st[ax];
            ib += coords[ax] * b_st[ax];
        }
        out.push(op.eval_f32(ad[ia], bd[ib]));
        for ax in (0..rank).rev() {
            coords[ax] += 1;
            if coords[ax] < out_dims[ax] {
                break;
            }
            coords[ax] = 0;
        }
    }
    Ok(OnnxTensor::f32(out_dims, out))
}

fn broadcast_strides(pad: &[usize]) -> Vec<usize> {
    let mut st = vec![0usize; pad.len()];
    let mut cur = 1usize;
    for i in (0..pad.len()).rev() {
        st[i] = if pad[i] == 1 { 0 } else { cur };
        cur *= pad[i];
    }
    st
}

fn op_reduce_mean(
    x: &OnnxTensor,
    axes: &[i64],
    keepdims: bool,
) -> Result<OnnxTensor, SemanticError> {
    let xd = x.as_f32()?;
    let rank = x.dims.len();
    let ax_raw = *axes.first().unwrap_or(&-1);
    let ax = if ax_raw < 0 {
        (rank as i64 + ax_raw) as usize
    } else {
        ax_raw as usize
    };
    let outer: usize = x.dims[..ax].iter().copied().product::<usize>().max(1);
    let dim = x.dims[ax];
    let inner: usize = x.dims[ax + 1..].iter().copied().product::<usize>().max(1);

    let mut out_dims = x.dims.clone();
    if keepdims {
        out_dims[ax] = 1;
    } else {
        out_dims.remove(ax);
    }

    let inv = 1.0 / (dim as f32);
    let mut out = vec![0.0f32; outer * inner];
    if inner == 1 {
        for o in 0..outer {
            out[o] = xd[o * dim..(o + 1) * dim].iter().sum::<f32>() * inv;
        }
    } else {
        for o in 0..outer {
            for in_idx in 0..inner {
                let mut sum = 0.0f32;
                for c in 0..dim {
                    sum += xd[(o * dim + c) * inner + in_idx];
                }
                out[o * inner + in_idx] = sum * inv;
            }
        }
    }
    Ok(OnnxTensor::f32(out_dims, out))
}

fn op_softmax(x: &OnnxTensor, axis_raw: i64) -> Result<OnnxTensor, SemanticError> {
    let xd = x.as_f32()?;
    let rank = x.dims.len() as i64;
    let axis = if axis_raw < 0 {
        (rank + axis_raw) as usize
    } else {
        axis_raw as usize
    };
    let outer: usize = x.dims[..axis].iter().copied().product::<usize>().max(1);
    let dim = x.dims[axis];
    let mut out = vec![0.0f32; xd.len()];
    for o in 0..outer {
        let s = &xd[o * dim..(o + 1) * dim];
        let d = &mut out[o * dim..(o + 1) * dim];
        let max_v = s.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut sum = 0.0f32;
        for (dst, &v) in d.iter_mut().zip(s.iter()) {
            let e = (v - max_v).exp();
            *dst = e;
            sum += e;
        }
        let inv = 1.0 / sum;
        for dst in d.iter_mut() {
            *dst *= inv;
        }
    }
    Ok(OnnxTensor::f32(x.dims.clone(), out))
}

fn op_matmul(a: &OnnxTensor, b: &OnnxTensor) -> Result<OnnxTensor, SemanticError> {
    let ad = a.as_f32()?;
    let bd = b.as_f32()?;
    let (ar, br) = (a.dims.len(), b.dims.len());
    let (m, k, n) = (a.dims[ar - 2], a.dims[ar - 1], b.dims[br - 1]);
    let batch_total: usize = a.dims[..ar - 2].iter().copied().product::<usize>().max(1);
    let mut out_dims = a.dims[..ar - 2].to_vec();
    out_dims.push(m);
    out_dims.push(n);

    let mut out = vec![0.0f32; batch_total * m * n];
    for batch in 0..batch_total {
        let a_s = &ad[batch * m * k..(batch + 1) * m * k];
        let b_s = if bd.len() == k * n {
            bd
        } else {
            &bd[batch * k * n..(batch + 1) * k * n]
        };
        let o_s = &mut out[batch * m * n..(batch + 1) * m * n];
        for i in 0..m {
            let a_row = &a_s[i * k..(i + 1) * k];
            let o_row = &mut o_s[i * n..(i + 1) * n];
            for (kk, &av) in a_row.iter().enumerate() {
                let b_row = &b_s[kk * n..(kk + 1) * n];
                for (dst, &bv) in o_row.iter_mut().zip(b_row.iter()) {
                    *dst += av * bv;
                }
            }
        }
    }
    Ok(OnnxTensor::f32(out_dims, out))
}

/// Abramowitz & Stegun formula 7.1.26 approximation for erf(x) (max error ~1.5e-7).
fn fast_erf_f32(x: f32) -> f32 {
    let sign = if x < 0.0 { -1.0f32 } else { 1.0f32 };
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * ax);
    let y = 1.0
        - (((((1.0614054 * t - 1.453152) * t) + 1.4214137) * t - 0.28449674) * t + 0.2548296)
            * t
            * (-ax * ax).exp();
    sign * y
}

fn row_major_strides(dims: &[usize]) -> Vec<usize> {
    let mut st = vec![1usize; dims.len()];
    let mut cur = 1usize;
    for i in (0..dims.len()).rev() {
        st[i] = cur;
        cur *= dims[i];
    }
    st
}

// ---------- Minimal Zero-Dependency ONNX Protobuf Reader ----------

fn read_varint(buf: &[u8], idx: &mut usize) -> Result<u64, SemanticError> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *idx < buf.len() {
        let b = buf[*idx];
        *idx += 1;
        val |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
    }
    Err(SemanticError::OnnxFormat("unterminated varint".into()))
}

type PbField<'a> = (u64, u64, &'a [u8]);

fn iter_pb(buf: &[u8]) -> Result<Vec<PbField<'_>>, SemanticError> {
    let mut i = 0usize;
    let mut fields = Vec::new();
    while i < buf.len() {
        let tag = read_varint(buf, &mut i)?;
        let fn_ = tag >> 3;
        let wt = tag & 7;
        match wt {
            0 => {
                let start = i;
                let _ = read_varint(buf, &mut i)?;
                fields.push((fn_, wt, &buf[start..i]));
            }
            1 => {
                if i + 8 > buf.len() {
                    return Err(SemanticError::OnnxFormat("truncated fixed64".into()));
                }
                fields.push((fn_, wt, &buf[i..i + 8]));
                i += 8;
            }
            2 => {
                let len = read_varint(buf, &mut i)? as usize;
                if i + len > buf.len() {
                    return Err(SemanticError::OnnxFormat("truncated bytes".into()));
                }
                fields.push((fn_, wt, &buf[i..i + len]));
                i += len;
            }
            5 => {
                if i + 4 > buf.len() {
                    return Err(SemanticError::OnnxFormat("truncated fixed32".into()));
                }
                fields.push((fn_, wt, &buf[i..i + 4]));
                i += 4;
            }
            _ => {
                return Err(SemanticError::OnnxFormat(format!(
                    "unsupported protobuf wire type {wt}"
                )));
            }
        }
    }
    Ok(fields)
}

fn decode_varint_slice(b: &[u8]) -> Result<u64, SemanticError> {
    let mut i = 0usize;
    read_varint(b, &mut i)
}

fn parse_value_info_name(b: &[u8]) -> Result<String, SemanticError> {
    for (fn_, wt, val) in iter_pb(b)? {
        if fn_ == 1 && wt == 2 {
            return Ok(String::from_utf8_lossy(val).into_owned());
        }
    }
    Ok(String::new())
}

type AttrParsed = (String, Option<i64>, Vec<i64>, Option<OnnxTensor>);

fn parse_attr_proto(b: &[u8]) -> Result<AttrParsed, SemanticError> {
    let mut name = String::new();
    let mut val_i = None;
    let mut val_is = Vec::new();
    let mut val_t = None;
    for (fn_, wt, val) in iter_pb(b)? {
        match (fn_, wt) {
            (1, 2) => name = String::from_utf8_lossy(val).into_owned(),
            (3, 0) => val_i = Some(decode_varint_slice(val)? as i64),
            (8, 0) => val_is.push(decode_varint_slice(val)? as i64),
            (8, 2) => {
                let mut idx = 0usize;
                while idx < val.len() {
                    val_is.push(read_varint(val, &mut idx)? as i64);
                }
            }
            (5, 2) => {
                let (_, t) = parse_tensor_proto(val)?;
                val_t = Some(t);
            }
            _ => {}
        }
    }
    Ok((name, val_i, val_is, val_t))
}

fn parse_tensor_proto(b: &[u8]) -> Result<(String, OnnxTensor), SemanticError> {
    let mut name = String::new();
    let mut dims = Vec::new();
    let mut dtype = 1u64;
    let mut raw_data: Option<&[u8]> = None;
    let mut float_data = Vec::new();
    let mut int32_data = Vec::new();
    let mut int64_data = Vec::new();

    for (fn_, wt, val) in iter_pb(b)? {
        match (fn_, wt) {
            (1, 0) => dims.push(decode_varint_slice(val)? as usize),
            (1, 2) => {
                let mut idx = 0usize;
                while idx < val.len() {
                    dims.push(read_varint(val, &mut idx)? as usize);
                }
            }
            (2, 0) => dtype = decode_varint_slice(val)?,
            (4, 5) => float_data.push(f32::from_le_bytes(val.try_into().unwrap())),
            (4, 2) => {
                let (chunks, _) = val.as_chunks::<4>();
                float_data.extend(chunks.iter().map(|&c| f32::from_le_bytes(c)));
            }
            (5, 0) => int32_data.push(decode_varint_slice(val)? as i32),
            (5, 2) => {
                let mut idx = 0usize;
                while idx < val.len() {
                    int32_data.push(read_varint(val, &mut idx)? as i32);
                }
            }
            (7, 0) => int64_data.push(decode_varint_slice(val)? as i64),
            (7, 2) => {
                let mut idx = 0usize;
                while idx < val.len() {
                    int64_data.push(read_varint(val, &mut idx)? as i64);
                }
            }
            (8, 2) => name = String::from_utf8_lossy(val).into_owned(),
            (9, 2) => raw_data = Some(val),
            _ => {}
        }
    }

    let tensor = match dtype {
        1 => {
            // FLOAT
            let v = if let Some(raw) = raw_data {
                let (chunks, _) = raw.as_chunks::<4>();
                chunks.iter().map(|&c| f32::from_le_bytes(c)).collect()
            } else {
                float_data
            };
            OnnxTensor::f32(dims, v)
        }
        2 => {
            // UINT8
            let v = if let Some(raw) = raw_data {
                raw.to_vec()
            } else {
                int32_data.into_iter().map(|x| x as u8).collect()
            };
            OnnxTensor {
                dims,
                data: OnnxData::U8(v),
            }
        }
        3 => {
            // INT8
            let v = if let Some(raw) = raw_data {
                raw.iter().map(|&b| b as i8).collect()
            } else {
                int32_data.into_iter().map(|x| x as i8).collect()
            };
            OnnxTensor {
                dims,
                data: OnnxData::I8(v),
            }
        }
        6 => {
            // INT32
            let v = if let Some(raw) = raw_data {
                let (chunks, _) = raw.as_chunks::<4>();
                chunks.iter().map(|&c| i32::from_le_bytes(c)).collect()
            } else {
                int32_data
            };
            OnnxTensor {
                dims,
                data: OnnxData::I32(v),
            }
        }
        7 => {
            // INT64
            let v = if let Some(raw) = raw_data {
                let (chunks, _) = raw.as_chunks::<8>();
                chunks.iter().map(|&c| i64::from_le_bytes(c)).collect()
            } else {
                int64_data
            };
            OnnxTensor::i64(dims, v)
        }
        other => {
            return Err(SemanticError::OnnxFormat(format!(
                "unsupported ONNX TensorProto dtype {other}"
            )));
        }
    };

    Ok((name, tensor))
}
